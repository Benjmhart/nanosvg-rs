/* Differential-test oracle around the unmodified upstream nanosvg sources.
 * Compiled by build.rs into a static library used only by tests. */
#include <stdlib.h>
#include <string.h>
#include <stdint.h>

#define NANOSVG_IMPLEMENTATION
#define NANOSVGRAST_IMPLEMENTATION
#include "nanosvg.h"
#include "nanosvgrast.h"

typedef struct Dump {
    unsigned char* data;
    size_t len;
    size_t cap;
} Dump;

static void dump_bytes(Dump* d, const void* p, size_t n) {
    if (d->len + n > d->cap) {
        size_t cap = d->cap ? d->cap * 2 : 1024;
        while (cap < d->len + n) cap *= 2;
        unsigned char* nd = (unsigned char*)realloc(d->data, cap);
        if (nd == NULL) {
            free(d->data);
            d->data = NULL;
            d->len = 0;
            d->cap = 0;
            return;
        }
        d->data = nd;
        d->cap = cap;
    }
    memcpy(d->data + d->len, p, n);
    d->len += n;
}

static void dump_u32(Dump* d, uint32_t v) { dump_bytes(d, &v, sizeof v); }
static void dump_i32(Dump* d, int32_t v) { dump_bytes(d, &v, sizeof v); }
static void dump_u8(Dump* d, uint8_t v) { dump_bytes(d, &v, 1); }
static void dump_f32(Dump* d, float v) {
    uint32_t bits;
    memcpy(&bits, &v, sizeof bits);
    dump_u32(d, bits);
}

static void dump_str(Dump* d, const char* s, size_t maxlen) {
    size_t n = 0;
    if (s != NULL) {
        while (n < maxlen && s[n] != '\0') n++;
    }
    dump_u32(d, (uint32_t)n);
    if (n) dump_bytes(d, s, n);
}

static void dump_gradient(Dump* d, const NSVGgradient* g, int paint_type) {
    int i;
    dump_i32(d, (int32_t)g->spread);
    for (i = 0; i < 6; i++) dump_f32(d, g->xform[i]);
    /* The canonical dump records fx/fy only for radial gradients. */
    if (paint_type == NSVG_PAINT_RADIAL_GRADIENT) {
        dump_f32(d, g->fx);
        dump_f32(d, g->fy);
    }
    dump_u32(d, (uint32_t)g->nstops);
    for (i = 0; i < g->nstops; i++) {
        dump_u32(d, g->stops[i].color);
        dump_f32(d, g->stops[i].offset);
    }
}

static void dump_paint(Dump* d, const NSVGpaint* p) {
    dump_i32(d, (int32_t)p->type);
    if (p->type == NSVG_PAINT_COLOR) {
        dump_u32(d, p->color);
    } else if ((p->type == NSVG_PAINT_LINEAR_GRADIENT ||
                p->type == NSVG_PAINT_RADIAL_GRADIENT) && p->gradient != NULL) {
        dump_u8(d, 1);
        dump_gradient(d, p->gradient, (int)p->type);
    } else {
        dump_u8(d, 0);
    }
}

unsigned char* oracle_dump_image(const void* image_ptr, size_t* out_len) {
    const NSVGimage* image = (const NSVGimage*)image_ptr;
    Dump d = {NULL, 0, 0};
    const NSVGshape* shape;
    uint32_t nshapes = 0;
    int i;

    if (image == NULL) {
        *out_len = 0;
        return NULL;
    }
    for (shape = image->shapes; shape != NULL; shape = shape->next) nshapes++;

    dump_bytes(&d, "NSV1", 4);
    dump_f32(&d, image->width);
    dump_f32(&d, image->height);
    dump_u32(&d, nshapes);

    for (shape = image->shapes; shape != NULL; shape = shape->next) {
        const NSVGpath* path;
        uint32_t npaths = 0;
        for (path = shape->paths; path != NULL; path = path->next) npaths++;

        dump_str(&d, shape->id, 64);
        dump_paint(&d, &shape->fill);
        dump_paint(&d, &shape->stroke);
        dump_f32(&d, shape->opacity);
        dump_f32(&d, shape->strokeWidth);
        dump_f32(&d, shape->strokeDashOffset);
        for (i = 0; i < 8; i++) dump_f32(&d, shape->strokeDashArray[i]);
        dump_i32(&d, (int32_t)shape->strokeDashCount);
        dump_i32(&d, (int32_t)shape->strokeLineJoin);
        dump_i32(&d, (int32_t)shape->strokeLineCap);
        dump_f32(&d, shape->miterLimit);
        dump_i32(&d, (int32_t)shape->fillRule);
        dump_u8(&d, shape->paintOrder);
        dump_u8(&d, shape->flags);
        for (i = 0; i < 4; i++) dump_f32(&d, shape->bounds[i]);
        dump_str(&d, shape->fillGradient, 64);
        dump_str(&d, shape->strokeGradient, 64);
        for (i = 0; i < 6; i++) dump_f32(&d, shape->xform[i]);
        dump_u32(&d, npaths);

        for (path = shape->paths; path != NULL; path = path->next) {
            int j;
            dump_u32(&d, (uint32_t)path->npts);
            for (j = 0; j < path->npts * 2; j++) dump_f32(&d, path->pts[j]);
            dump_u8(&d, (uint8_t)(path->closed != 0));
            for (j = 0; j < 4; j++) dump_f32(&d, path->bounds[j]);
        }
    }
    *out_len = d.len;
    return d.data;
}

void oracle_free_buf(unsigned char* p) { free(p); }

void* oracle_parse(const unsigned char* data, size_t len, const char* units, float dpi) {
    unsigned char* copy = (unsigned char*)calloc(len + 256, 1);
    NSVGimage* image;
    if (copy == NULL) return NULL;
    if (len) memcpy(copy, data, len);
    image = nsvgParse((char*)copy, units, dpi);
    free(copy);
    return image;
}

void* oracle_parse_file(const char* filename, const char* units, float dpi) {
    return nsvgParseFromFile(filename, units, dpi);
}

unsigned char* oracle_duplicate_path_dump(const void* image_ptr, size_t shape_idx,
                                          size_t path_idx, size_t* out_len) {
    const NSVGimage* image = (const NSVGimage*)image_ptr;
    const NSVGshape* shape;
    const NSVGpath* path;
    NSVGpath* dup;
    Dump d = {NULL, 0, 0};
    size_t i;
    int j;

    *out_len = 0;
    if (image == NULL) return NULL;
    shape = image->shapes;
    for (i = 0; i < shape_idx && shape != NULL; i++) shape = shape->next;
    if (shape == NULL) return NULL;
    path = shape->paths;
    for (i = 0; i < path_idx && path != NULL; i++) path = path->next;
    if (path == NULL) return NULL;

    dup = nsvgDuplicatePath((NSVGpath*)path);
    if (dup == NULL) return NULL;

    dump_bytes(&d, "NSP1", 4);
    dump_u32(&d, (uint32_t)dup->npts);
    for (j = 0; j < dup->npts * 2; j++) dump_f32(&d, dup->pts[j]);
    dump_u8(&d, (uint8_t)(dup->closed != 0));
    for (j = 0; j < 4; j++) dump_f32(&d, dup->bounds[j]);

    free(dup->pts);
    free(dup);
    *out_len = d.len;
    return d.data;
}

void oracle_free_image(void* image) {
    if (image != NULL) nsvgDelete((NSVGimage*)image);
}

void* oracle_create_rasterizer(void) {
    return nsvgCreateRasterizer();
}

void oracle_delete_rasterizer(void* rast) {
    if (rast != NULL) nsvgDeleteRasterizer((NSVGrasterizer*)rast);
}

void oracle_rasterize_with(void* rast, const void* image_ptr, float tx, float ty, float scale,
                           unsigned char* dst, int w, int h, int stride) {
    nsvgRasterize((NSVGrasterizer*)rast, (NSVGimage*)image_ptr, tx, ty, scale, dst, w, h, stride);
}

int oracle_rasterize(const void* image_ptr, float tx, float ty, float scale,
                     unsigned char* dst, int w, int h, int stride) {
    NSVGrasterizer* r = nsvgCreateRasterizer();
    if (r == NULL) return 0;
    nsvgRasterize(r, (NSVGimage*)image_ptr, tx, ty, scale, dst, w, h, stride);
    nsvgDeleteRasterizer(r);
    return 1;
}
