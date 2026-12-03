#import <Foundation/Foundation.h>
#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#import <ImageIO/ImageIO.h>
#import <QuickLookThumbnailing/QuickLookThumbnailing.h>
#import <Quartz/Quartz.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

static const int32_t LV_QL_STATUS_OK = 0;
static const int32_t LV_QL_STATUS_UNAVAILABLE = 1;
static const int32_t LV_QL_STATUS_ERROR = 2;

static const int32_t LV_QL_MODE_OPEN = 0;
static const int32_t LV_QL_MODE_TOGGLE = 1;
static const int32_t LV_QL_MODE_SYNC = 2;

@interface LVThumbnailWaitState : NSObject
@property (nonatomic) BOOL timedOut;
@property (nonatomic) int32_t status;
@property (nonatomic) uint8_t *bytes;
@property (nonatomic) size_t length;
@end

@implementation LVThumbnailWaitState
@end

int32_t lv_ql_generate_thumbnail_png(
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
        state.timedOut = NO;
        state.status = LV_QL_STATUS_UNAVAILABLE;
        state.bytes = NULL;
        state.length = 0;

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
                    if (state.timedOut) {
                        if (localBytes != NULL) {
                            free(localBytes);
                        }
                    } else {
                        state.status = localStatus;
                        state.bytes = localBytes;
                        state.length = localLen;
                    }
                }

                dispatch_semaphore_signal(sem);
            }
        }];

        dispatch_time_t deadline = dispatch_time(DISPATCH_TIME_NOW, (int64_t)(15 * NSEC_PER_SEC));
        long waitResult = dispatch_semaphore_wait(sem, deadline);

        if (waitResult != 0) {
            [[QLThumbnailGenerator sharedGenerator] cancelRequest:request];
            @synchronized (state) {
                state.timedOut = YES;
                if (state.bytes != NULL) {
                    free(state.bytes);
                    state.bytes = NULL;
                    state.length = 0;
                }
            }
            return LV_QL_STATUS_UNAVAILABLE;
        }

        @synchronized (state) {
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

void lv_ql_free_buffer(uint8_t *data) {
    if (data != NULL) {
        free(data);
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
