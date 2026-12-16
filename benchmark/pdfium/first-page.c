#define _POSIX_C_SOURCE 200809L
#include <fpdfview.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>

static double timestamp_ms(void) {
    struct timespec time;
    clock_gettime(CLOCK_MONOTONIC, &time);
    return 1000.0 * time.tv_sec + time.tv_nsec / 1000000.0;
}

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    double start = timestamp_ms();
    FPDF_InitLibrary();
    FPDF_DOCUMENT document = FPDF_LoadDocument(argv[1], NULL);
    if (!document) return 3;
    FPDF_PAGE page = FPDF_LoadPage(document, 0);
    if (!page) return 4;
    int width = 780;
    int height = (int)(FPDF_GetPageHeightF(page) / FPDF_GetPageWidthF(page) * width + .5);
    FPDF_BITMAP bitmap = FPDFBitmap_Create(width, height, 0);
    if (!bitmap) return 5;
    FPDFBitmap_FillRect(bitmap, 0, 0, width, height, 0xffffffffu);
    FPDF_RenderPageBitmap(bitmap, page, 0, 0, width, height, 0, FPDF_ANNOT);
    double elapsed = timestamp_ms() - start;

    unsigned char *pixels = FPDFBitmap_GetBuffer(bitmap);
    int stride = FPDFBitmap_GetStride(bitmap);
    int marker = 0;
    for (int y = 0; y < height; ++y) {
        for (int x = 0; x < width; ++x) {
            unsigned char *p = pixels + y * stride + x * 4;
            if (p[0] >= 128 && p[0] <= 230 && p[1] < 40 && p[2] > 220) ++marker;
        }
    }

    FPDFBitmap_Destroy(bitmap);
    FPDF_ClosePage(page);
    FPDF_CloseDocument(document);
    FPDF_DestroyLibrary();
    if (marker < 1000) return 6;
    printf("%.2f\n", elapsed);
    return 0;
}
