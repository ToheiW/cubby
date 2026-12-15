#import <Foundation/Foundation.h>
#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#import <ImageIO/ImageIO.h>
#import <QuickLookThumbnailing/QuickLookThumbnailing.h>
#import <Quartz/Quartz.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static const int32_t LV_QL_STATUS_OK = 0;
static const int32_t LV_QL_STATUS_UNAVAILABLE = 1;
static const int32_t LV_QL_STATUS_ERROR = 2;
static const int32_t LV_QL_STATUS_TIMEOUT = 3;
static const int32_t LV_QL_STATUS_CANCELLED = 4;

static const int32_t LV_QL_MODE_OPEN = 0;
static const int32_t LV_QL_MODE_TOGGLE = 1;
static const int32_t LV_QL_MODE_SYNC = 2;

@interface LVThumbnailWaitState : NSObject
@property (nonatomic) BOOL finished;
@property (nonatomic) BOOL cancelled;
@property (nonatomic) int32_t status;
@property (nonatomic) uint8_t *bytes;
@property (nonatomic) size_t length;
@property (nonatomic, strong, nullable) QLThumbnailGenerationRequest *request;
@property (nonatomic, strong, nullable) dispatch_semaphore_t semaphore;
@end

@implementation LVThumbnailWaitState
@end

static NSObject *lv_inbox_thumbnail_lock(void) {
    static NSObject *lock = nil;
    static dispatch_once_t onceToken;
    dispatch_once(&onceToken, ^{
        lock = [[NSObject alloc] init];
    });
    return lock;
}

static LVThumbnailWaitState *g_active_inbox_thumbnail = nil;

static void lv_cancel_wait_state(LVThumbnailWaitState * _Nullable prev) {
    if (prev == nil) {
        return;
    }
    QLThumbnailGenerationRequest *req = nil;
    dispatch_semaphore_t sem = nil;
    @synchronized (prev) {
        if (!prev.finished && !prev.cancelled) {
            prev.cancelled = YES;
            prev.status = LV_QL_STATUS_CANCELLED;
            req = prev.request;
            sem = prev.semaphore;
        }
    }
    if (req != nil) {
        [[QLThumbnailGenerator sharedGenerator] cancelRequest:req];
    }
    if (sem != nil) {
        dispatch_semaphore_signal(sem);
    }
}

void lv_ql_cancel_inbox_thumbnail(void) {
    @autoreleasepool {
        LVThumbnailWaitState *prev = nil;
        @synchronized (lv_inbox_thumbnail_lock()) {
            prev = g_active_inbox_thumbnail;
            g_active_inbox_thumbnail = nil;
        }
        lv_cancel_wait_state(prev);
    }
}

int32_t lv_ql_generate_thumbnail_png_ex(
    const char *path_utf8,
    uint32_t max_pixel_size,
    int32_t is_inbox,
    uint8_t **out_data,
    size_t *out_len
) {
    if (path_utf8 == NULL || max_pixel_size == 0 || out_data == NULL || out_len == NULL) {
        return LV_QL_STATUS_ERROR;
    }

    *out_data = NULL;
    *out_len = 0;

    @autoreleasepool {
        NSString *pathStr = [NSString stringWithUTF8String:path_utf8];
        if (pathStr == nil || pathStr.length == 0) {
            return LV_QL_STATUS_UNAVAILABLE;
        }

        NSURL *fileURL = [NSURL fileURLWithPath:pathStr isDirectory:NO];
        if (fileURL == nil) {
            return LV_QL_STATUS_UNAVAILABLE;
        }

        // Request crisp Retina scale (2.0) while capping output bitmap to max_pixel_size.
        CGFloat scale = 2.0;
        CGFloat pointSize = (CGFloat)max_pixel_size / scale;
        QLThumbnailGenerationRequest *request = [[QLThumbnailGenerationRequest alloc]
            initWithFileAtURL:fileURL
                         size:CGSizeMake(pointSize, pointSize)
                        scale:scale
          representationTypes:QLThumbnailGenerationRequestRepresentationTypeThumbnail];
        request.iconMode = NO;

        dispatch_semaphore_t sem = dispatch_semaphore_create(0);
        LVThumbnailWaitState *state = [[LVThumbnailWaitState alloc] init];
        state.finished = NO;
        state.cancelled = NO;
        state.status = LV_QL_STATUS_UNAVAILABLE;
        state.bytes = NULL;
        state.length = 0;
        state.request = request;
        state.semaphore = sem;

        if (is_inbox != 0) {
            LVThumbnailWaitState *prev = nil;
            @synchronized (lv_inbox_thumbnail_lock()) {
                prev = g_active_inbox_thumbnail;
                g_active_inbox_thumbnail = state;
            }
            lv_cancel_wait_state(prev);
        }

        [[QLThumbnailGenerator sharedGenerator]
            generateBestRepresentationForRequest:request
                               completionHandler:^(
                                   QLThumbnailRepresentation * _Nullable thumbnail,
                                   NSError * _Nullable error
                               ) {
            @autoreleasepool {
                int32_t localStatus = LV_QL_STATUS_UNAVAILABLE;
                uint8_t *localBytes = NULL;
                size_t localLen = 0;

                if (error != nil) {
                    fprintf(
                        stderr,
                        "[QuickLookThumbnail] error for %s: domain=%s code=%ld desc=%s\n",
                        pathStr.UTF8String,
                        error.domain ? error.domain.UTF8String : "unknown",
                        (long)error.code,
                        error.localizedDescription ? error.localizedDescription.UTF8String : ""
                    );
                }

                // Strictly reject generic Finder icons — accept only real content thumbnails.
                if (error == nil &&
                    thumbnail != nil &&
                    thumbnail.type == QLThumbnailRepresentationTypeThumbnail &&
                    thumbnail.CGImage != NULL) {
                    CFMutableDataRef pngData = CFDataCreateMutable(kCFAllocatorDefault, 0);
                    if (pngData != NULL) {
                        CGImageDestinationRef dest = CGImageDestinationCreateWithData(
                            pngData,
                            CFSTR("public.png"),
                            1,
                            NULL
                        );
                        if (dest != NULL) {
                            CGImageDestinationAddImage(dest, thumbnail.CGImage, NULL);
                            if (CGImageDestinationFinalize(dest)) {
                                CFIndex dataLen = CFDataGetLength(pngData);
                                if (dataLen > 0) {
                                    uint8_t *buf = (uint8_t *)malloc((size_t)dataLen);
                                    if (buf != NULL) {
                                        memcpy(buf, CFDataGetBytePtr(pngData), (size_t)dataLen);
                                        localBytes = buf;
                                        localLen = (size_t)dataLen;
                                        localStatus = LV_QL_STATUS_OK;
                                    } else {
                                        localStatus = LV_QL_STATUS_ERROR;
                                    }
                                }
                            } else {
                                localStatus = LV_QL_STATUS_ERROR;
                            }
                            CFRelease(dest);
                        } else {
                            localStatus = LV_QL_STATUS_ERROR;
                        }
                        CFRelease(pngData);
                    } else {
                        localStatus = LV_QL_STATUS_ERROR;
                    }
                }

                @synchronized (state) {
                    if (state.finished || state.cancelled) {
                        if (localBytes != NULL) {
                            free(localBytes);
                        }
                    } else {
                        state.status = localStatus;
                        state.bytes = localBytes;
                        state.length = localLen;
                        state.finished = YES;
                    }
                }

                dispatch_semaphore_signal(sem);
            }
        }];

        dispatch_time_t deadline = dispatch_time(DISPATCH_TIME_NOW, (int64_t)(15 * NSEC_PER_SEC));
        long waitResult = dispatch_semaphore_wait(sem, deadline);

        if (is_inbox != 0) {
            @synchronized (lv_inbox_thumbnail_lock()) {
                if (g_active_inbox_thumbnail == state) {
                    g_active_inbox_thumbnail = nil;
                }
            }
        }

        if (waitResult != 0) {
            [[QLThumbnailGenerator sharedGenerator] cancelRequest:request];
            fprintf(
                stderr,
                "[QuickLookThumbnail] timed out after 15s for %s\n",
                pathStr.UTF8String
            );
            @synchronized (state) {
                state.finished = YES;
                if (state.bytes != NULL) {
                    free(state.bytes);
                    state.bytes = NULL;
                    state.length = 0;
                }
                return state.cancelled ? LV_QL_STATUS_CANCELLED : LV_QL_STATUS_TIMEOUT;
            }
        }

        @synchronized (state) {
            state.finished = YES;
            if (state.cancelled) {
                if (state.bytes != NULL) {
                    free(state.bytes);
                    state.bytes = NULL;
                    state.length = 0;
                }
                return LV_QL_STATUS_CANCELLED;
            }
            if (state.status == LV_QL_STATUS_OK && state.bytes != NULL && state.length > 0) {
                *out_data = state.bytes;
                *out_len = state.length;
                state.bytes = NULL;
                state.length = 0;
                return LV_QL_STATUS_OK;
            }
            if (state.bytes != NULL) {
                free(state.bytes);
                state.bytes = NULL;
                state.length = 0;
            }
            return state.status;
        }
    }
}

int32_t lv_ql_generate_thumbnail_png(
    const char *path_utf8,
    uint32_t max_pixel_size,
    uint8_t **out_data,
    size_t *out_len
) {
    return lv_ql_generate_thumbnail_png_ex(path_utf8, max_pixel_size, 0, out_data, out_len);
}

void lv_ql_free_buffer(uint8_t *data) {
    if (data != NULL) {
        free(data);
    }
}

int32_t lv_pdf_extract_text(
    const char *path_utf8,
    size_t max_chars,
    uint8_t **out_data,
    size_t *out_len
) {
    if (path_utf8 == NULL || out_data == NULL || out_len == NULL) {
        return LV_QL_STATUS_ERROR;
    }

    *out_data = NULL;
    *out_len = 0;

    @autoreleasepool {
        NSString *pathStr = [NSString stringWithUTF8String:path_utf8];
        if (pathStr == nil || pathStr.length == 0) {
            return LV_QL_STATUS_UNAVAILABLE;
        }

        NSURL *fileURL = [NSURL fileURLWithPath:pathStr isDirectory:NO];
        if (fileURL == nil) {
            return LV_QL_STATUS_UNAVAILABLE;
        }

        PDFDocument *doc = [[PDFDocument alloc] initWithURL:fileURL];
        if (doc == nil) {
            return LV_QL_STATUS_UNAVAILABLE;
        }

        NSMutableString *combined = [NSMutableString string];
        NSUInteger pageCount = doc.pageCount;
        for (NSUInteger i = 0; i < pageCount; i++) {
            PDFPage *page = [doc pageAtIndex:i];
            NSString *pageText = page.string;
            if (pageText != nil && pageText.length > 0) {
                if (combined.length > 0) {
                    [combined appendString:@"\n\n"];
                }
                [combined appendString:pageText];
            }
            if (max_chars > 0 && combined.length > max_chars) {
                break;
            }
        }

        if (combined.length == 0) {
            return LV_QL_STATUS_OK;
        }

        NSData *utf8Data = [combined dataUsingEncoding:NSUTF8StringEncoding];
        if (utf8Data == nil || utf8Data.length == 0) {
            return LV_QL_STATUS_OK;
        }

        uint8_t *buf = (uint8_t *)malloc(utf8Data.length);
        if (buf == NULL) {
            return LV_QL_STATUS_ERROR;
        }
        memcpy(buf, utf8Data.bytes, utf8Data.length);
        *out_data = buf;
        *out_len = utf8Data.length;
        return LV_QL_STATUS_OK;
    }
}

int32_t lv_image_downscale_jpeg(
    const char *path_utf8,
    uint32_t max_pixel_size,
    uint8_t **out_data,
    size_t *out_len
) {
    if (path_utf8 == NULL || max_pixel_size == 0 || out_data == NULL || out_len == NULL) {
        return LV_QL_STATUS_ERROR;
    }

    *out_data = NULL;
    *out_len = 0;

    @autoreleasepool {
        NSString *pathStr = [NSString stringWithUTF8String:path_utf8];
        if (pathStr == nil || pathStr.length == 0) {
            return LV_QL_STATUS_UNAVAILABLE;
        }

        NSURL *fileURL = [NSURL fileURLWithPath:pathStr isDirectory:NO];
        if (fileURL == nil) {
            return LV_QL_STATUS_UNAVAILABLE;
        }

        NSDictionary *sourceOpts = @{
            (NSString *)kCGImageSourceShouldCache: @NO,
        };
        CGImageSourceRef source = CGImageSourceCreateWithURL(
            (__bridge CFURLRef)fileURL,
            (__bridge CFDictionaryRef)sourceOpts
        );
        if (source == NULL) {
            return LV_QL_STATUS_UNAVAILABLE;
        }

        NSDictionary *thumbOpts = @{
            (NSString *)kCGImageSourceCreateThumbnailFromImageAlways: @YES,
            (NSString *)kCGImageSourceCreateThumbnailWithTransform: @YES,
            (NSString *)kCGImageSourceShouldCacheImmediately: @YES,
            (NSString *)kCGImageSourceThumbnailMaxPixelSize: @(max_pixel_size),
        };
        CGImageRef cgImage = CGImageSourceCreateThumbnailAtIndex(
            source,
            0,
            (__bridge CFDictionaryRef)thumbOpts
        );
        CFRelease(source);

        if (cgImage == NULL) {
            return LV_QL_STATUS_UNAVAILABLE;
        }

        // JPEG does not support alpha; composite transparent images onto white so PNGs/WebPs
        // never render with black backgrounds or trigger ImageIO alpha warnings.
        CGImageRef encodeImage = cgImage;
        CGImageRef flattenedImage = NULL;
        CGImageAlphaInfo alphaInfo = CGImageGetAlphaInfo(cgImage);
        BOOL hasAlpha = (alphaInfo != kCGImageAlphaNone &&
                         alphaInfo != kCGImageAlphaNoneSkipLast &&
                         alphaInfo != kCGImageAlphaNoneSkipFirst);
        if (hasAlpha) {
            size_t width = CGImageGetWidth(cgImage);
            size_t height = CGImageGetHeight(cgImage);
            if (width > 0 && height > 0) {
                CGColorSpaceRef colorSpace = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
                if (colorSpace == NULL) {
                    colorSpace = CGColorSpaceCreateDeviceRGB();
                }
                if (colorSpace != NULL) {
                    CGContextRef ctx = CGBitmapContextCreate(
                        NULL,
                        width,
                        height,
                        8,
                        0,
                        colorSpace,
                        (CGBitmapInfo)(kCGImageAlphaNoneSkipLast | kCGBitmapByteOrder32Big)
                    );
                    CGColorSpaceRelease(colorSpace);
                    if (ctx != NULL) {
                        CGRect rect = CGRectMake(0, 0, (CGFloat)width, (CGFloat)height);
                        CGContextSetRGBFillColor(ctx, 1.0, 1.0, 1.0, 1.0);
                        CGContextFillRect(ctx, rect);
                        CGContextDrawImage(ctx, rect, cgImage);
                        flattenedImage = CGBitmapContextCreateImage(ctx);
                        CGContextRelease(ctx);
                        if (flattenedImage != NULL) {
                            encodeImage = flattenedImage;
                        }
                    }
                }
            }
        }

        int32_t status = LV_QL_STATUS_ERROR;
        CFMutableDataRef jpegData = CFDataCreateMutable(kCFAllocatorDefault, 0);
        if (jpegData != NULL) {
            CGImageDestinationRef dest = CGImageDestinationCreateWithData(
                jpegData,
                CFSTR("public.jpeg"),
                1,
                NULL
            );
            if (dest != NULL) {
                NSDictionary *encOpts = @{
                    (NSString *)kCGImageDestinationLossyCompressionQuality: @(0.85),
                };
                CGImageDestinationAddImage(dest, encodeImage, (__bridge CFDictionaryRef)encOpts);
                if (CGImageDestinationFinalize(dest)) {
                    CFIndex dataLen = CFDataGetLength(jpegData);
                    if (dataLen > 0) {
                        uint8_t *buf = (uint8_t *)malloc((size_t)dataLen);
                        if (buf != NULL) {
                            memcpy(buf, CFDataGetBytePtr(jpegData), (size_t)dataLen);
                            *out_data = buf;
                            *out_len = (size_t)dataLen;
                            status = LV_QL_STATUS_OK;
                        }
                    }
                }
                CFRelease(dest);
            }
            CFRelease(jpegData);
        }
        if (flattenedImage != NULL) {
            CGImageRelease(flattenedImage);
        }
        CGImageRelease(cgImage);
        return status;
    }
}

int32_t lv_pdf_render_thumbnail_jpeg(
    const char *path_utf8,
    uint32_t max_pixel_size,
    uint8_t **out_data,
    size_t *out_len
) {
    if (path_utf8 == NULL || max_pixel_size == 0 || out_data == NULL || out_len == NULL) {
        return LV_QL_STATUS_ERROR;
    }

    *out_data = NULL;
    *out_len = 0;

    @autoreleasepool {
        NSString *pathStr = [NSString stringWithUTF8String:path_utf8];
        if (pathStr == nil || pathStr.length == 0) {
            return LV_QL_STATUS_UNAVAILABLE;
        }

        NSURL *fileURL = [NSURL fileURLWithPath:pathStr isDirectory:NO];
        if (fileURL == nil) {
            return LV_QL_STATUS_UNAVAILABLE;
        }

        CGPDFDocumentRef doc = CGPDFDocumentCreateWithURL((__bridge CFURLRef)fileURL);
        if (doc == NULL) {
            return LV_QL_STATUS_UNAVAILABLE;
        }

        if ((CGPDFDocumentIsEncrypted(doc) && !CGPDFDocumentIsUnlocked(doc)) ||
            CGPDFDocumentGetNumberOfPages(doc) < 1) {
            CGPDFDocumentRelease(doc);
            return LV_QL_STATUS_UNAVAILABLE;
        }

        CGPDFPageRef page = CGPDFDocumentGetPage(doc, 1);
        if (page == NULL) {
            CGPDFDocumentRelease(doc);
            return LV_QL_STATUS_UNAVAILABLE;
        }

        CGRect box = CGPDFPageGetBoxRect(page, kCGPDFCropBox);
        if (CGRectIsEmpty(box) || box.size.width <= 0 || box.size.height <= 0) {
            box = CGPDFPageGetBoxRect(page, kCGPDFMediaBox);
        }
        if (CGRectIsEmpty(box) || box.size.width <= 0 || box.size.height <= 0) {
            CGPDFDocumentRelease(doc);
            return LV_QL_STATUS_UNAVAILABLE;
        }

        int rotation = CGPDFPageGetRotationAngle(page);
        CGFloat pageW = box.size.width;
        CGFloat pageH = box.size.height;
        if (rotation == 90 || rotation == 270 || rotation == -90 || rotation == -270) {
            CGFloat tmp = pageW;
            pageW = pageH;
            pageH = tmp;
        }

        CGFloat maxDim = pageW > pageH ? pageW : pageH;
        CGFloat scale = (CGFloat)max_pixel_size / maxDim;
        if (scale > 2.0) {
            scale = 2.0;
        }
        size_t width = (size_t)fmax(1.0, round(pageW * scale));
        size_t height = (size_t)fmax(1.0, round(pageH * scale));

        CGColorSpaceRef colorSpace = CGColorSpaceCreateDeviceRGB();
        if (colorSpace == NULL) {
            CGPDFDocumentRelease(doc);
            return LV_QL_STATUS_ERROR;
        }

        CGContextRef ctx = CGBitmapContextCreate(
            NULL,
            width,
            height,
            8,
            0,
            colorSpace,
            (CGBitmapInfo)(kCGImageAlphaNoneSkipLast | kCGBitmapByteOrder32Big)
        );
        CGColorSpaceRelease(colorSpace);
        if (ctx == NULL) {
            CGPDFDocumentRelease(doc);
            return LV_QL_STATUS_ERROR;
        }

        CGRect targetRect = CGRectMake(0, 0, (CGFloat)width, (CGFloat)height);
        CGContextSetRGBFillColor(ctx, 1.0, 1.0, 1.0, 1.0);
        CGContextFillRect(ctx, targetRect);
        CGContextSetInterpolationQuality(ctx, kCGInterpolationHigh);
        CGContextSetRenderingIntent(ctx, kCGRenderingIntentDefault);

        CGAffineTransform transform = CGPDFPageGetDrawingTransform(
            page,
            kCGPDFCropBox,
            targetRect,
            0,
            true
        );
        CGContextConcatCTM(ctx, transform);
        CGContextDrawPDFPage(ctx, page);

        CGImageRef cgImage = CGBitmapContextCreateImage(ctx);
        CGContextRelease(ctx);
        CGPDFDocumentRelease(doc);

        if (cgImage == NULL) {
            return LV_QL_STATUS_ERROR;
        }

        int32_t status = LV_QL_STATUS_ERROR;
        CFMutableDataRef jpegData = CFDataCreateMutable(kCFAllocatorDefault, 0);
        if (jpegData != NULL) {
            CGImageDestinationRef dest = CGImageDestinationCreateWithData(
                jpegData,
                CFSTR("public.jpeg"),
                1,
                NULL
            );
            if (dest != NULL) {
                NSDictionary *encOpts = @{
                    (NSString *)kCGImageDestinationLossyCompressionQuality: @(0.82),
                };
                CGImageDestinationAddImage(dest, cgImage, (__bridge CFDictionaryRef)encOpts);
                if (CGImageDestinationFinalize(dest)) {
                    CFIndex dataLen = CFDataGetLength(jpegData);
                    if (dataLen > 0) {
                        uint8_t *buf = (uint8_t *)malloc((size_t)dataLen);
                        if (buf != NULL) {
                            memcpy(buf, CFDataGetBytePtr(jpegData), (size_t)dataLen);
                            *out_data = buf;
                            *out_len = (size_t)dataLen;
                            status = LV_QL_STATUS_OK;
                        }
                    }
                }
                CFRelease(dest);
            }
            CFRelease(jpegData);
        }
        CGImageRelease(cgImage);
        return status;
    }
}

@interface LVQuickLookController : NSObject <QLPreviewPanelDataSource, QLPreviewPanelDelegate>
@property (atomic, strong, nullable) NSURL *currentURL;
+ (instancetype)shared;
- (BOOL)hasActiveItem;
@end

@implementation LVQuickLookController

+ (instancetype)shared {
    static LVQuickLookController *instance = nil;
    static dispatch_once_t onceToken;
    dispatch_once(&onceToken, ^{
        instance = [[LVQuickLookController alloc] init];
    });
    return instance;
}

- (BOOL)hasActiveItem {
    return self.currentURL != nil;
}

- (NSInteger)numberOfPreviewItemsInPreviewPanel:(QLPreviewPanel *)panel {
    (void)panel;
    return self.currentURL != nil ? 1 : 0;
}

- (id<QLPreviewItem>)previewPanel:(QLPreviewPanel *)panel previewItemAtIndex:(NSInteger)index {
    (void)panel;
    (void)index;
    return self.currentURL;
}

- (BOOL)previewPanel:(QLPreviewPanel *)panel handleEvent:(NSEvent *)event {
    if (event.type == NSEventTypeKeyDown) {
        // Space (49) or Escape (53) dismisses the native Quick Look panel cleanly.
        if (event.keyCode == 49 || event.keyCode == 53) {
            [panel orderOut:nil];
            return YES;
        }
    }
    return NO;
}

@end

@implementation NSWindow (LVQuickLookControl)

- (BOOL)acceptsPreviewPanelControl:(QLPreviewPanel *)panel {
    (void)panel;
    return [LVQuickLookController shared].hasActiveItem;
}

- (void)beginPreviewPanelControl:(QLPreviewPanel *)panel {
    LVQuickLookController *controller = [LVQuickLookController shared];
    panel.dataSource = controller;
    panel.delegate = controller;
}

- (void)endPreviewPanelControl:(QLPreviewPanel *)panel {
    LVQuickLookController *controller = [LVQuickLookController shared];
    if (panel.dataSource == controller) {
        panel.dataSource = nil;
    }
    if (panel.delegate == controller) {
        panel.delegate = nil;
    }
}

@end

static BOOL lv_ql_urls_equal(NSURL * _Nullable a, NSURL * _Nullable b) {
    if (a == nil || b == nil) {
        return NO;
    }
    return [[a standardizedURL] isEqual:[b standardizedURL]];
}

int32_t lv_ql_open_preview_panel(const char *path_utf8, int32_t mode) {
    if (path_utf8 == NULL) {
        return LV_QL_STATUS_ERROR;
    }
    if (mode != LV_QL_MODE_OPEN && mode != LV_QL_MODE_TOGGLE && mode != LV_QL_MODE_SYNC) {
        return LV_QL_STATUS_ERROR;
    }

    @autoreleasepool {
        if (mode == LV_QL_MODE_SYNC && ![QLPreviewPanel sharedPreviewPanelExists]) {
            return LV_QL_STATUS_OK;
        }

        NSString *pathStr = [NSString stringWithUTF8String:path_utf8];
        if (pathStr == nil || pathStr.length == 0) {
            return LV_QL_STATUS_UNAVAILABLE;
        }

        NSURL *fileURL = [NSURL fileURLWithPath:pathStr isDirectory:NO];
        if (fileURL == nil) {
            return LV_QL_STATUS_UNAVAILABLE;
        }

        void (^openBlock)(void) = ^{
            @autoreleasepool {
                LVQuickLookController *controller = [LVQuickLookController shared];

                if (mode == LV_QL_MODE_SYNC) {
                    if (![QLPreviewPanel sharedPreviewPanelExists]) {
                        return;
                    }
                    QLPreviewPanel *panel = [QLPreviewPanel sharedPreviewPanel];
                    if (![panel isVisible]) {
                        return;
                    }
                    controller.currentURL = fileURL;
                    [panel updateController];
                    panel.currentPreviewItemIndex = 0;
                    [panel reloadData];
                    [panel refreshCurrentPreviewItem];
                    return;
                }

                if (mode == LV_QL_MODE_TOGGLE && [QLPreviewPanel sharedPreviewPanelExists]) {
                    QLPreviewPanel *panel = [QLPreviewPanel sharedPreviewPanel];
                    if ([panel isVisible] && lv_ql_urls_equal(controller.currentURL, fileURL)) {
                        controller.currentURL = nil;
                        [panel orderOut:nil];
                        return;
                    }
                }

                controller.currentURL = fileURL;
                QLPreviewPanel *panel = [QLPreviewPanel sharedPreviewPanel];
                BOOL wasVisible = [panel isVisible];
                [panel makeKeyAndOrderFront:nil];
                [panel updateController];
                panel.currentPreviewItemIndex = 0;
                [panel reloadData];
                if (wasVisible) {
                    [panel refreshCurrentPreviewItem];
                }
            }
        };

        if ([NSThread isMainThread]) {
            openBlock();
        } else {
            dispatch_async(dispatch_get_main_queue(), openBlock);
        }

        return LV_QL_STATUS_OK;
    }
}

void lv_ql_close_preview_panel(void) {
    @autoreleasepool {
        if (![QLPreviewPanel sharedPreviewPanelExists]) {
            [LVQuickLookController shared].currentURL = nil;
            return;
        }

        void (^closeBlock)(void) = ^{
            @autoreleasepool {
                [LVQuickLookController shared].currentURL = nil;
                if ([QLPreviewPanel sharedPreviewPanelExists]) {
                    QLPreviewPanel *panel = [QLPreviewPanel sharedPreviewPanel];
                    if ([panel isVisible]) {
                        [panel orderOut:nil];
                    }
                }
            }
        };

        if ([NSThread isMainThread]) {
            closeBlock();
        } else {
            dispatch_async(dispatch_get_main_queue(), closeBlock);
        }
    }
}
