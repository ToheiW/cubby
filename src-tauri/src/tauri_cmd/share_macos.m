#import <AppKit/AppKit.h>
#import <Foundation/Foundation.h>
#include <stddef.h>
#include <stdint.h>

static const int32_t LV_SHARE_OK = 0;
static const int32_t LV_SHARE_ERR_INVALID_ARG = 1;
static const int32_t LV_SHARE_ERR_PASTEBOARD = 2;
static const int32_t LV_SHARE_ERR_NO_WINDOW = 3;

static NSArray<NSURL *> *lv_build_file_urls(const char *const *paths_utf8, size_t count) {
  if (paths_utf8 == NULL || count == 0) {
    return nil;
  }
  NSMutableArray<NSURL *> *urls = [NSMutableArray arrayWithCapacity:count];
  for (size_t i = 0; i < count; i++) {
    const char *raw = paths_utf8[i];
    if (raw == NULL) {
      return nil;
    }
    NSString *path = [NSString stringWithUTF8String:raw];
    if (path == nil || path.length == 0) {
      return nil;
    }
    NSURL *url = [NSURL fileURLWithPath:path isDirectory:NO];
    if (url == nil) {
      return nil;
    }
    [urls addObject:url];
  }
  return urls;
}

static NSWindow *lv_resolve_window(void *ns_window_ptr) {
  if (ns_window_ptr != NULL) {
    return (__bridge NSWindow *)ns_window_ptr;
  }
  NSWindow *key = [NSApp keyWindow];
  if (key != nil) {
    return key;
  }
  return [NSApp mainWindow];
}

static NSRect lv_anchor_rect_in_view(NSView *view, double x, double y, double width, double height) {
  NSRect bounds = view.bounds;
  CGFloat w = width > 1.0 ? (CGFloat)width : 1.0;
  CGFloat h = height > 1.0 ? (CGFloat)height : 1.0;
  CGFloat rx = (CGFloat)x;
  CGFloat ry = view.isFlipped ? (CGFloat)y : (bounds.size.height - (CGFloat)y - h);

  if (rx < bounds.origin.x) {
    rx = bounds.origin.x;
  } else if (rx > NSMaxX(bounds) - 1.0) {
    rx = NSMaxX(bounds) - 1.0;
  }
  if (ry < bounds.origin.y) {
    ry = bounds.origin.y;
  } else if (ry > NSMaxY(bounds) - 1.0) {
    ry = NSMaxY(bounds) - 1.0;
  }
  return NSMakeRect(rx, ry, w, h);
}

int32_t lv_share_copy_files(const char *const *paths_utf8, size_t count) {
  @autoreleasepool {
    NSArray<NSURL *> *urls = lv_build_file_urls(paths_utf8, count);
    if (urls == nil || urls.count == 0) {
      return LV_SHARE_ERR_INVALID_ARG;
    }
    NSPasteboard *pb = [NSPasteboard generalPasteboard];
    [pb clearContents];
    BOOL ok = [pb writeObjects:urls];
    return ok ? LV_SHARE_OK : LV_SHARE_ERR_PASTEBOARD;
  }
}

int32_t lv_share_copy_text(const char *text_utf8) {
  @autoreleasepool {
    if (text_utf8 == NULL) {
      return LV_SHARE_ERR_INVALID_ARG;
    }
    NSString *text = [NSString stringWithUTF8String:text_utf8];
    if (text == nil) {
      return LV_SHARE_ERR_INVALID_ARG;
    }
    NSPasteboard *pb = [NSPasteboard generalPasteboard];
    [pb clearContents];
    BOOL ok = [pb setString:text forType:NSPasteboardTypeString];
    return ok ? LV_SHARE_OK : LV_SHARE_ERR_PASTEBOARD;
  }
}

static int32_t lv_present_picker(
    void *ns_window_ptr,
    NSArray *items,
    double x,
    double y,
    double width,
    double height
) {
  if (items == nil || items.count == 0) {
    return LV_SHARE_ERR_INVALID_ARG;
  }
  NSWindow *window = lv_resolve_window(ns_window_ptr);
  NSView *contentView = window.contentView;
  if (contentView == nil) {
    return LV_SHARE_ERR_NO_WINDOW;
  }
  NSRect rect = lv_anchor_rect_in_view(contentView, x, y, width, height);
  NSSharingServicePicker *picker = [[NSSharingServicePicker alloc] initWithItems:items];
  [picker showRelativeToRect:rect ofView:contentView preferredEdge:NSRectEdgeMinY];
  return LV_SHARE_OK;
}

int32_t lv_share_show_picker_files(
    void *ns_window_ptr,
    const char *const *paths_utf8,
    size_t count,
    double x,
    double y,
    double width,
    double height
) {
  @autoreleasepool {
    NSArray<NSURL *> *urls = lv_build_file_urls(paths_utf8, count);
    return lv_present_picker(ns_window_ptr, urls, x, y, width, height);
  }
}

int32_t lv_share_show_picker_text(
    void *ns_window_ptr,
    const char *text_utf8,
    double x,
    double y,
    double width,
    double height
) {
  @autoreleasepool {
    if (text_utf8 == NULL) {
      return LV_SHARE_ERR_INVALID_ARG;
    }
    NSString *text = [NSString stringWithUTF8String:text_utf8];
    if (text == nil) {
      return LV_SHARE_ERR_INVALID_ARG;
    }
    return lv_present_picker(ns_window_ptr, @[text], x, y, width, height);
  }
}
