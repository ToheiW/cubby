#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#import <CoreText/CoreText.h>
#import <Foundation/Foundation.h>
#import <WebKit/WebKit.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

static const int32_t LV_WEBKIT_PDF_OK = 0;
static const int32_t LV_WEBKIT_PDF_ERR_INVALID_ARG = 1;
static const int32_t LV_WEBKIT_PDF_ERR_LOAD_FAILED = 2;
static const int32_t LV_WEBKIT_PDF_ERR_TIMEOUT = 3;
static const int32_t LV_WEBKIT_PDF_ERR_PRINT_FAILED = 4;
static const int32_t LV_WEBKIT_PDF_ERR_INTERNAL = 5;

static const CGFloat LV_A4_WIDTH_PT = 595.28;
static const CGFloat LV_A4_HEIGHT_PT = 841.89;
static const CGFloat LV_FOOTER_MARGIN_X_PT = 39.69;
static const CGFloat LV_FOOTER_BASELINE_Y_PT = 20.0;
static const CGFloat LV_FOOTER_FONT_SIZE_PT = 8.0;
static const CGFloat LV_FOOTER_MIN_GAP_PT = 12.0;

static char *lv_strdup_nsstring(NSString *message) {
  if (message == nil) {
    return NULL;
  }
  const char *utf8 = [message UTF8String];
  if (utf8 == NULL) {
    return NULL;
  }
  return strdup(utf8);
}

static BOOL lv_should_allow_navigation_url(NSURL *url) {
  if (url == nil) {
    return NO;
  }
  NSString *scheme = url.scheme.lowercaseString;
  if (scheme == nil) {
    return NO;
  }
  return [scheme isEqualToString:@"about"] || [scheme isEqualToString:@"data"];
}

static BOOL lv_stamp_pdf_footers(
    NSString *pdfPath,
    NSString * _Nullable footerLeft,
    NSString * _Nullable *outError
) {
  NSURL *srcURL = [NSURL fileURLWithPath:pdfPath isDirectory:NO];
  if (srcURL == nil) {
    if (outError != NULL) {
      *outError = @"Failed to construct source PDF URL for footer stamping";
    }
    return NO;
  }

  CGPDFDocumentRef srcDoc = CGPDFDocumentCreateWithURL((__bridge CFURLRef)srcURL);
  if (srcDoc == NULL) {
    if (outError != NULL) {
      *outError = @"Failed to open rendered PDF for footer stamping";
    }
    return NO;
  }

  size_t pageCount = CGPDFDocumentGetNumberOfPages(srcDoc);
  if (pageCount == 0) {
    CGPDFDocumentRelease(srcDoc);
    if (outError != NULL) {
      *outError = @"Rendered PDF contains zero pages";
    }
    return NO;
  }

  NSString *tmpPath = [pdfPath stringByAppendingString:@".stamped.tmp"];
  NSURL *tmpURL = [NSURL fileURLWithPath:tmpPath isDirectory:NO];
  CGRect defaultMediaBox = CGRectMake(0.0, 0.0, LV_A4_WIDTH_PT, LV_A4_HEIGHT_PT);
  CGContextRef pdfCtx =
      CGPDFContextCreateWithURL((__bridge CFURLRef)tmpURL, &defaultMediaBox, NULL);
  if (pdfCtx == NULL) {
    CGPDFDocumentRelease(srcDoc);
    if (outError != NULL) {
      *outError = @"Failed to create temporary PDF context for footer stamping";
    }
    return NO;
  }

  NSFont *footerFont = [NSFont systemFontOfSize:LV_FOOTER_FONT_SIZE_PT weight:NSFontWeightRegular];
  CGColorSpaceRef colorSpace = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
  const CGFloat mutedComponents[4] = { 100.0 / 255.0, 116.0 / 255.0, 139.0 / 255.0, 1.0 };
  CGColorRef mutedColor = colorSpace != NULL ? CGColorCreate(colorSpace, mutedComponents) : NULL;
  if (colorSpace != NULL) {
    CGColorSpaceRelease(colorSpace);
  }

  NSMutableDictionary<NSString *, id> *textAttrs = [NSMutableDictionary dictionary];
  if (footerFont != nil) {
    textAttrs[(__bridge NSString *)kCTFontAttributeName] = footerFont;
  }
  if (mutedColor != NULL) {
    textAttrs[(__bridge NSString *)kCTForegroundColorAttributeName] = (__bridge id)mutedColor;
  }

  NSString *trimmedLeft =
      [footerLeft stringByTrimmingCharactersInSet:[NSCharacterSet whitespaceAndNewlineCharacterSet]];
  CTLineRef baseLeftLine = NULL;
  CTLineRef ellipsisToken = NULL;
  if (trimmedLeft.length > 0) {
    NSAttributedString *leftAttrStr =
        [[NSAttributedString alloc] initWithString:trimmedLeft attributes:textAttrs];
    baseLeftLine = CTLineCreateWithAttributedString((__bridge CFAttributedStringRef)leftAttrStr);
    NSAttributedString *ellipsisAttrStr =
        [[NSAttributedString alloc] initWithString:@"\u2026" attributes:textAttrs];
    ellipsisToken =
        CTLineCreateWithAttributedString((__bridge CFAttributedStringRef)ellipsisAttrStr);
  }

  for (size_t pageIndex = 1; pageIndex <= pageCount; pageIndex++) {
    CGPDFPageRef page = CGPDFDocumentGetPage(srcDoc, pageIndex);
    if (page == NULL) {
      continue;
    }

    CGRect mediaBox = CGPDFPageGetBoxRect(page, kCGPDFMediaBox);
    if (CGRectIsEmpty(mediaBox)) {
      mediaBox = defaultMediaBox;
    }

    CFDataRef boxData = CFDataCreate(NULL, (const UInt8 *)&mediaBox, sizeof(CGRect));
    CFDictionaryRef pageInfo = NULL;
    if (boxData != NULL) {
      const void *keys[1] = { kCGPDFContextMediaBox };
      const void *values[1] = { boxData };
      pageInfo = CFDictionaryCreate(
          NULL,
          keys,
          values,
          1,
          &kCFTypeDictionaryKeyCallBacks,
          &kCFTypeDictionaryValueCallBacks
      );
    }

    CGPDFContextBeginPage(pdfCtx, pageInfo);
    if (pageInfo != NULL) {
      CFRelease(pageInfo);
    }
    if (boxData != NULL) {
      CFRelease(boxData);
    }

    CGContextSaveGState(pdfCtx);
    CGContextDrawPDFPage(pdfCtx, page);
    CGContextRestoreGState(pdfCtx);

    CGContextSaveGState(pdfCtx);
    CGContextSetTextMatrix(pdfCtx, CGAffineTransformIdentity);

    NSString *pageLabel = [NSString stringWithFormat:@"Page %zu of %zu", pageIndex, pageCount];
    NSAttributedString *rightAttrStr =
        [[NSAttributedString alloc] initWithString:pageLabel attributes:textAttrs];
    CTLineRef rightLine =
        CTLineCreateWithAttributedString((__bridge CFAttributedStringRef)rightAttrStr);
    CGFloat rightWidth =
        rightLine != NULL ? (CGFloat)CTLineGetTypographicBounds(rightLine, NULL, NULL, NULL) : 0.0;

    CGFloat leftX = mediaBox.origin.x + LV_FOOTER_MARGIN_X_PT;
    CGFloat rightEdgeX = mediaBox.origin.x + mediaBox.size.width - LV_FOOTER_MARGIN_X_PT;
    CGFloat baselineY = mediaBox.origin.y + LV_FOOTER_BASELINE_Y_PT;

    if (baseLeftLine != NULL) {
      CGFloat maxLeftWidth = (rightEdgeX - rightWidth - LV_FOOTER_MIN_GAP_PT) - leftX;
      if (maxLeftWidth > 0.0) {
        CGFloat leftWidth = (CGFloat)CTLineGetTypographicBounds(baseLeftLine, NULL, NULL, NULL);
        CTLineRef lineToDraw = baseLeftLine;
        CTLineRef truncatedLine = NULL;
        if (leftWidth > maxLeftWidth && ellipsisToken != NULL) {
          truncatedLine = CTLineCreateTruncatedLine(
              baseLeftLine,
              maxLeftWidth,
              kCTLineTruncationEnd,
              ellipsisToken
          );
          if (truncatedLine != NULL) {
            lineToDraw = truncatedLine;
          }
        }
        CGContextSetTextPosition(pdfCtx, leftX, baselineY);
        CTLineDraw(lineToDraw, pdfCtx);
        if (truncatedLine != NULL) {
          CFRelease(truncatedLine);
        }
      }
    }

    if (rightLine != NULL) {
      CGFloat rightX = rightEdgeX - rightWidth;
      if (rightX < leftX) {
        rightX = leftX;
      }
      CGContextSetTextPosition(pdfCtx, rightX, baselineY);
      CTLineDraw(rightLine, pdfCtx);
      CFRelease(rightLine);
    }

    CGContextRestoreGState(pdfCtx);
    CGPDFContextEndPage(pdfCtx);
  }

  CGPDFContextClose(pdfCtx);
  CGContextRelease(pdfCtx);
  if (baseLeftLine != NULL) {
    CFRelease(baseLeftLine);
  }
  if (ellipsisToken != NULL) {
    CFRelease(ellipsisToken);
  }
  if (mutedColor != NULL) {
    CGColorRelease(mutedColor);
  }
  CGPDFDocumentRelease(srcDoc);

  NSError *replaceError = nil;
  BOOL replaced = [[NSFileManager defaultManager] replaceItemAtURL:srcURL
                                                     withItemAtURL:tmpURL
                                                    backupItemName:nil
                                                           options:0
                                                  resultingItemURL:nil
                                                             error:&replaceError];
  if (!replaced) {
    [[NSFileManager defaultManager] removeItemAtURL:tmpURL error:nil];
    if (outError != NULL) {
      *outError = [NSString
          stringWithFormat:@"Failed to finalize stamped PDF file: %@",
                           replaceError.localizedDescription ?: @"unknown error"];
    }
    return NO;
  }

  return YES;
}

@interface LVWebKitPdfResultBox : NSObject
@property(nonatomic, assign) BOOL completed;
@property(nonatomic, assign) int32_t status;
@property(nonatomic, copy, nullable) NSString *errorMessage;
@property(nonatomic, strong, nullable) dispatch_semaphore_t semaphore;
- (BOOL)isCompleted;
- (void)resolveWithStatus:(int32_t)status errorMessage:(nullable NSString *)message;
@end

@implementation LVWebKitPdfResultBox

- (BOOL)isCompleted {
  @synchronized(self) {
    return self.completed;
  }
}

- (void)resolveWithStatus:(int32_t)status errorMessage:(nullable NSString *)message {
  dispatch_semaphore_t sem = nil;
  @synchronized(self) {
    if (self.completed) {
      return;
    }
    self.completed = YES;
    self.status = status;
    self.errorMessage = message;
    sem = self.semaphore;
  }
  if (sem != nil) {
    dispatch_semaphore_signal(sem);
  }
}

@end

@interface LVWebKitPdfSession : NSObject <WKNavigationDelegate, WKUIDelegate>
@property(nonatomic, copy) NSString *html;
@property(nonatomic, copy) NSString *outputPath;
@property(nonatomic, assign) uint32_t timeoutMs;
@property(nonatomic, strong) LVWebKitPdfResultBox *resultBox;
@property(nonatomic, strong, nullable) NSWindow *hostWindow;
@property(nonatomic, strong, nullable) WKWebView *webView;
@property(nonatomic, strong, nullable) dispatch_source_t timeoutTimer;
@property(nonatomic, assign) BOOL finished;
@property(nonatomic, assign) BOOL didStartPrint;
@property(nonatomic, assign) BOOL printInFlight;
@property(nonatomic, copy, nullable) NSString *footerLeft;
- (void)startOnMainThread;
- (void)cancelWithTimeoutOnMainThread;
@end

static NSMutableSet<LVWebKitPdfSession *> *lv_active_sessions(void) {
  static NSMutableSet<LVWebKitPdfSession *> *sessions = nil;
  static dispatch_once_t onceToken;
  dispatch_once(&onceToken, ^{
    sessions = [NSMutableSet set];
  });
  return sessions;
}

@implementation LVWebKitPdfSession

- (void)startOnMainThread {
  [lv_active_sessions() addObject:self];
  [NSApplication sharedApplication];

  NSRect a4Rect = NSMakeRect(0.0, 0.0, LV_A4_WIDTH_PT, LV_A4_HEIGHT_PT);
  NSRect offscreenRect = NSMakeRect(-10000.0, -10000.0, LV_A4_WIDTH_PT, LV_A4_HEIGHT_PT);

  WKWebViewConfiguration *config = [[WKWebViewConfiguration alloc] init];
  config.websiteDataStore = [WKWebsiteDataStore nonPersistentDataStore];
  config.preferences.javaScriptCanOpenWindowsAutomatically = NO;

  WKWebView *webView = [[WKWebView alloc] initWithFrame:a4Rect configuration:config];
  webView.navigationDelegate = self;
  webView.UIDelegate = self;

  NSWindow *hostWindow = [[NSWindow alloc]
      initWithContentRect:offscreenRect
                styleMask:NSWindowStyleMaskBorderless
                  backing:NSBackingStoreBuffered
                    defer:NO];
  hostWindow.alphaValue = 0.0;
  hostWindow.ignoresMouseEvents = YES;
  hostWindow.releasedWhenClosed = NO;
  [hostWindow setExcludedFromWindowsMenu:YES];
  hostWindow.contentView = webView;
  [hostWindow orderBack:nil];

  self.webView = webView;
  self.hostWindow = hostWindow;

  dispatch_source_t timer =
      dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, dispatch_get_main_queue());
  if (timer != nil) {
    uint64_t delayNs = (uint64_t)self.timeoutMs * NSEC_PER_MSEC;
    dispatch_source_set_timer(
        timer,
        dispatch_time(DISPATCH_TIME_NOW, (int64_t)delayNs),
        DISPATCH_TIME_FOREVER,
        50 * NSEC_PER_MSEC
    );
    __weak typeof(self) weakSelf = self;
    dispatch_source_set_event_handler(timer, ^{
      [weakSelf cancelWithTimeoutOnMainThread];
    });
    self.timeoutTimer = timer;
    dispatch_resume(timer);
  }

  [webView loadHTMLString:self.html baseURL:nil];
}

- (void)cancelWithTimeoutOnMainThread {
  NSString *msg = [NSString
      stringWithFormat:@"macOS WebKit PDF render timed out after %u ms", self.timeoutMs];
  [self finishOnMainThreadWithStatus:LV_WEBKIT_PDF_ERR_TIMEOUT errorMessage:msg];
}

- (void)teardownResourcesAndReleaseSessionOnMainThread {
  if (self.webView != nil) {
    [self.webView stopLoading];
    self.webView.navigationDelegate = nil;
    self.webView.UIDelegate = nil;
    [self.webView removeFromSuperview];
    self.webView = nil;
  }

  if (self.hostWindow != nil) {
    [self.hostWindow close];
    self.hostWindow = nil;
  }

  [lv_active_sessions() removeObject:self];
}

- (void)finishOnMainThreadWithStatus:(int32_t)status errorMessage:(nullable NSString *)message {
  if (self.finished) {
    return;
  }
  self.finished = YES;

  if (self.timeoutTimer != nil) {
    dispatch_source_cancel(self.timeoutTimer);
    self.timeoutTimer = nil;
  }

  [self.resultBox resolveWithStatus:status errorMessage:message];

  // NSPrintOperation does not retain its delegate and continues using hostWindow/webView
  // until printOperationDidRun: fires. If a timeout or error happens while printing is in
  // flight, keep self and UI objects alive until the callback arrives.
  if (!self.printInFlight) {
    [self teardownResourcesAndReleaseSessionOnMainThread];
  }
}

- (void)beginPrintAfterSettle {
  if (self.finished || self.didStartPrint) {
    return;
  }
  self.didStartPrint = YES;

  if (@available(macOS 11.0, *)) {
    NSURL *outputURL = [NSURL fileURLWithPath:self.outputPath isDirectory:NO];
    if (outputURL == nil) {
      [self finishOnMainThreadWithStatus:LV_WEBKIT_PDF_ERR_INVALID_ARG
                            errorMessage:@"Failed to construct output file URL for PDF export"];
      return;
    }

    NSMutableDictionary<NSPrintInfoAttributeKey, id> *attrs = [NSMutableDictionary dictionary];
    attrs[NSPrintJobDisposition] = NSPrintSaveJob;
    attrs[NSPrintJobSavingURL] = outputURL;
    attrs[NSPrintHeaderAndFooter] = @NO;
    attrs[NSPrintScalingFactor] = @(1.0);
    attrs[NSPrintAllPages] = @YES;

    NSPrintInfo *printInfo = [[NSPrintInfo alloc] initWithDictionary:attrs];
    printInfo.paperSize = NSMakeSize(LV_A4_WIDTH_PT, LV_A4_HEIGHT_PT);
    printInfo.orientation = NSPaperOrientationPortrait;
    printInfo.topMargin = 0.0;
    printInfo.bottomMargin = 0.0;
    printInfo.leftMargin = 0.0;
    printInfo.rightMargin = 0.0;
    printInfo.horizontalPagination = NSPrintingPaginationModeFit;
    printInfo.verticalPagination = NSPrintingPaginationModeAutomatic;
    printInfo.horizontallyCentered = NO;
    printInfo.verticallyCentered = NO;

    NSPrintOperation *printOp = [self.webView printOperationWithPrintInfo:printInfo];
    if (printOp == nil) {
      [self finishOnMainThreadWithStatus:LV_WEBKIT_PDF_ERR_PRINT_FAILED
                            errorMessage:@"WKWebView failed to create NSPrintOperation"];
      return;
    }

    printOp.showsPrintPanel = NO;
    printOp.showsProgressPanel = NO;
    printOp.canSpawnSeparateThread = NO;

    self.printInFlight = YES;
    [printOp runOperationModalForWindow:self.hostWindow
                               delegate:self
                         didRunSelector:@selector(printOperationDidRun:success:contextInfo:)
                            contextInfo:NULL];
  } else {
    [self finishOnMainThreadWithStatus:LV_WEBKIT_PDF_ERR_INTERNAL
                          errorMessage:@"macOS 11.0 or later is required for WKWebView A4 PDF export"];
  }
}

- (void)printOperationDidRun:(NSPrintOperation *)printOperation
                     success:(BOOL)success
                 contextInfo:(void *)contextInfo {
  (void)printOperation;
  (void)contextInfo;
  self.printInFlight = NO;

  if (self.finished) {
    // Caller already timed out and its temp guard may have dropped; unlink any late output.
    [[NSFileManager defaultManager] removeItemAtPath:self.outputPath error:nil];
    [self teardownResourcesAndReleaseSessionOnMainThread];
    return;
  }

  if (!success) {
    [self finishOnMainThreadWithStatus:LV_WEBKIT_PDF_ERR_PRINT_FAILED
                          errorMessage:@"NSPrintOperation failed to save paginated A4 PDF"];
    return;
  }

  NSString *stampError = nil;
  if (!lv_stamp_pdf_footers(self.outputPath, self.footerLeft, &stampError)) {
    [self finishOnMainThreadWithStatus:LV_WEBKIT_PDF_ERR_PRINT_FAILED
                          errorMessage:stampError ?: @"Failed to stamp running PDF footers"];
    return;
  }

  [self finishOnMainThreadWithStatus:LV_WEBKIT_PDF_OK errorMessage:nil];
}

#pragma mark - WKNavigationDelegate

- (void)webView:(WKWebView *)webView
    decidePolicyForNavigationAction:(WKNavigationAction *)navigationAction
                    decisionHandler:(void (^)(WKNavigationActionPolicy))decisionHandler {
  (void)webView;
  BOOL allow = lv_should_allow_navigation_url(navigationAction.request.URL);
  decisionHandler(allow ? WKNavigationActionPolicyAllow : WKNavigationActionPolicyCancel);
}

- (void)webView:(WKWebView *)webView didFinishNavigation:(WKNavigation *)navigation {
  (void)navigation;
  if (self.finished || self.didStartPrint) {
    return;
  }

  // Wait for document.fonts.ready (bounded to 2.5s), force layout, and race two
  // requestAnimationFrame ticks against a 250ms fallback so offscreen occlusion never stalls.
  // Returns the running footer's left-side label from `.doc-footer-meta[data-footer-left]`.
  NSString *settleScript =
      @"if (document.fonts && document.fonts.ready) {"
       "  await Promise.race(["
       "    document.fonts.ready,"
       "    new Promise(resolve => setTimeout(resolve, 2500))"
       "  ]);"
       "}"
       "if (document.body) { void document.body.offsetHeight; }"
       "await Promise.race(["
       "  new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))),"
       "  new Promise(resolve => setTimeout(resolve, 250))"
       "]);"
       "const meta = document.querySelector('.doc-footer-meta');"
       "return meta ? (meta.getAttribute('data-footer-left') || '') : '';";

  __weak typeof(self) weakSelf = self;
  if (@available(macOS 11.0, *)) {
    [webView callAsyncJavaScript:settleScript
                       arguments:@{}
                         inFrame:nil
                  inContentWorld:[WKContentWorld pageWorld]
               completionHandler:^(id result, NSError *error) {
                 (void)error;
                 __strong typeof(weakSelf) strongSelf = weakSelf;
                 if (strongSelf == nil || strongSelf.finished) {
                   return;
                 }
                 if ([result isKindOfClass:[NSString class]]) {
                   strongSelf.footerLeft = (NSString *)result;
                 }
                 [strongSelf beginPrintAfterSettle];
               }];
  } else {
    [self beginPrintAfterSettle];
  }
}

- (void)webView:(WKWebView *)webView
    didFailNavigation:(WKNavigation *)navigation
            withError:(NSError *)error {
  (void)webView;
  (void)navigation;
  NSString *msg = [NSString
      stringWithFormat:@"WKWebView navigation failed: %@",
                       error.localizedDescription ?: @"unknown error"];
  [self finishOnMainThreadWithStatus:LV_WEBKIT_PDF_ERR_LOAD_FAILED errorMessage:msg];
}

- (void)webView:(WKWebView *)webView
    didFailProvisionalNavigation:(WKNavigation *)navigation
                       withError:(NSError *)error {
  (void)webView;
  (void)navigation;
  NSString *msg = [NSString
      stringWithFormat:@"WKWebView provisional navigation failed: %@",
                       error.localizedDescription ?: @"unknown error"];
  [self finishOnMainThreadWithStatus:LV_WEBKIT_PDF_ERR_LOAD_FAILED errorMessage:msg];
}

- (void)webViewWebContentProcessDidTerminate:(WKWebView *)webView {
  (void)webView;
  [self finishOnMainThreadWithStatus:LV_WEBKIT_PDF_ERR_LOAD_FAILED
                        errorMessage:@"WebKit content process terminated during PDF rendering"];
}

#pragma mark - WKUIDelegate

- (WKWebView *)webView:(WKWebView *)webView
    createWebViewWithConfiguration:(WKWebViewConfiguration *)configuration
               forNavigationAction:(WKNavigationAction *)navigationAction
                    windowFeatures:(WKWindowFeatures *)windowFeatures {
  (void)webView;
  (void)configuration;
  (void)navigationAction;
  (void)windowFeatures;
  return nil;
}

@end

void lv_webkit_free_string(char *ptr) {
  free(ptr);
}

int32_t lv_webkit_render_html_to_a4_pdf(
    const char *html_utf8,
    const char *output_path_utf8,
    uint32_t timeout_ms,
    char **out_error_utf8
) {
  @autoreleasepool {
    if (out_error_utf8 != NULL) {
      *out_error_utf8 = NULL;
    }
    if (html_utf8 == NULL || output_path_utf8 == NULL || timeout_ms == 0) {
      if (out_error_utf8 != NULL) {
        *out_error_utf8 = lv_strdup_nsstring(@"Invalid arguments to macOS WebKit PDF renderer");
      }
      return LV_WEBKIT_PDF_ERR_INVALID_ARG;
    }

    NSString *html = [NSString stringWithUTF8String:html_utf8];
    NSString *outputPath = [NSString stringWithUTF8String:output_path_utf8];
    if (html == nil || outputPath == nil || outputPath.length == 0) {
      if (out_error_utf8 != NULL) {
        *out_error_utf8 = lv_strdup_nsstring(@"Invalid UTF-8 HTML or output path");
      }
      return LV_WEBKIT_PDF_ERR_INVALID_ARG;
    }

    LVWebKitPdfResultBox *resultBox = [[LVWebKitPdfResultBox alloc] init];
    LVWebKitPdfSession *session = [[LVWebKitPdfSession alloc] init];
    session.html = html;
    session.outputPath = outputPath;
    session.timeoutMs = timeout_ms;
    session.resultBox = resultBox;

    if ([NSThread isMainThread]) {
      [session startOnMainThread];
      CFAbsoluteTime deadline = CFAbsoluteTimeGetCurrent() + ((double)timeout_ms / 1000.0);
      while (![resultBox isCompleted]) {
        if (CFAbsoluteTimeGetCurrent() >= deadline) {
          [session cancelWithTimeoutOnMainThread];
          break;
        }
        @autoreleasepool {
          NSDate *until = [NSDate dateWithTimeIntervalSinceNow:0.02];
          NSEvent *event = [NSApp nextEventMatchingMask:NSEventMaskAny
                                              untilDate:until
                                                 inMode:NSDefaultRunLoopMode
                                                dequeue:YES];
          if (event != nil) {
            [NSApp sendEvent:event];
            [NSApp updateWindows];
          }
        }
      }
    } else {
      dispatch_semaphore_t sem = dispatch_semaphore_create(0);
      resultBox.semaphore = sem;
      dispatch_async(dispatch_get_main_queue(), ^{
        [session startOnMainThread];
      });

      uint64_t waitMs = (uint64_t)timeout_ms + 500ULL;
      dispatch_time_t waitUntil =
          dispatch_time(DISPATCH_TIME_NOW, (int64_t)(waitMs * NSEC_PER_MSEC));
      long waitResult = dispatch_semaphore_wait(sem, waitUntil);
      if (waitResult != 0) {
        NSString *msg = [NSString
            stringWithFormat:@"macOS WebKit PDF render timed out after %u ms", timeout_ms];
        [resultBox resolveWithStatus:LV_WEBKIT_PDF_ERR_TIMEOUT errorMessage:msg];
        dispatch_async(dispatch_get_main_queue(), ^{
          [session cancelWithTimeoutOnMainThread];
        });
      }
    }

    int32_t finalStatus = LV_WEBKIT_PDF_ERR_INTERNAL;
    NSString *finalError = nil;
    @synchronized(resultBox) {
      finalStatus = resultBox.status;
      finalError = resultBox.errorMessage;
    }

    if (finalStatus != LV_WEBKIT_PDF_OK && out_error_utf8 != NULL) {
      *out_error_utf8 = lv_strdup_nsstring(finalError ?: @"macOS WebKit PDF rendering failed");
    }
    return finalStatus;
  }
}
