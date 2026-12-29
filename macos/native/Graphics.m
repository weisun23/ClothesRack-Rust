// Core Graphics 位图坐标与 Rust 保持一致，原点在左上角。图像解码和导出也在后台线程调用。
#import "Rack.h"
#import <CoreText/CoreText.h>
#import <Vision/Vision.h>

static CGColorSpaceRef CRSpace(void) {
    static CGColorSpaceRef space;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    });
    return space;
}
static CGBitmapInfo CRFormat(void) {
    return kCGBitmapByteOrder32Little | kCGImageAlphaPremultipliedFirst;
}
static CGContextRef CRBitmap(void *data, size_t w, size_t h) {
    return CGBitmapContextCreate(data, w, h, 8, 4 * w, CRSpace(), CRFormat());
}
CGImageRef CRCreateImage(const uint32_t *pixels, int w, int h) {
    if (!pixels || w <= 0 || h <= 0 || (uint64_t)w * h > 80000000) return NULL;
    CGDataProviderRef p = CGDataProviderCreateWithData(NULL, pixels, (size_t)w * h * 4, NULL);
    if (!p) return NULL;
    CGImageRef image =
        CGImageCreate(w, h, 8, 32, w * 4, CRSpace(), CRFormat(), p, NULL, false, kCGRenderingIntentDefault);
    CGDataProviderRelease(p);
    return image;
}

void *cr_context(uint32_t *src, int32_t w, int32_t h) {
    CGContextRef c = CRBitmap(src, w, h);
    if (!c) return NULL;
    CGContextTranslateCTM(c, 0, h);
    CGContextScaleCTM(c, 1, -1);
    CGContextSetLineCap(c, kCGLineCapRound);
    CGContextSetLineJoin(c, kCGLineJoinRound);
    CGContextSetInterpolationQuality(c, kCGInterpolationMedium);
    CGContextSaveGState(c);
    return c;
}
void cr_release_context(void *ctx) {
    CGContextRelease(ctx);
}
void cr_transform(void *ctx, float scale, int32_t shift, int32_t angle, int32_t x, int32_t y) {
    CGContextRef c = ctx;
    CGContextRestoreGState(c);
    CGContextSaveGState(c);
    CGContextScaleCTM(c, scale, scale);
    CGContextTranslateCTM(c, shift, 0);
    if (angle) {
        CGContextTranslateCTM(c, x, y);
        CGContextRotateCTM(c, angle * M_PI / 180.0);
    }
}
void cr_smooth(void *ctx, bool on) {
    CGContextSetShouldAntialias(ctx, on);
    CGContextSetInterpolationQuality(ctx, on ? kCGInterpolationHigh : kCGInterpolationNone);
}
void CRColor(CGContextRef c, uint32_t col, bool stroke) {
    CGFloat r = ((col >> 16) & 255) / 255., g = ((col >> 8) & 255) / 255., b = (col & 255) / 255.,
            a = (col >> 24) / 255.;
    if (stroke) CGContextSetRGBStrokeColor(c, r, g, b, a);
    else
        CGContextSetRGBFillColor(c, r, g, b, a);
}
void cr_shape(void *ctx, int32_t kind, CRRect box, float radius, uint32_t col) {
    if (box.w <= 0 || box.h <= 0 || !(col >> 24)) return;
    CGRect r = CRBox(box);
    CGContextRef c = ctx;
    CRColor(c, col, kind >= 2);
    if (kind == 0) {
        CGContextFillRect(c, r);
        return;
    }
    if (kind == 1) {
        CGFloat round = MIN(MAX(0, radius), MIN(box.w, box.h) / 2.);
        CGPathRef path = CGPathCreateWithRoundedRect(r, round, round, NULL);
        CGContextAddPath(c, path);
        CGContextFillPath(c);
        CGPathRelease(path);
        return;
    }
    CGContextSetLineWidth(c, MAX(0.1, radius));
    if (kind == 3) CGContextStrokeEllipseInRect(c, r);
    else
        CGContextStrokeRect(c, r);
}
void cr_line(void *ctx, const CRPoint *pts, size_t n, float width, uint32_t col, size_t style, bool fill) {
    if (!n || !pts || !(col >> 24)) return;
    CGContextRef c = ctx;
    CRColor(c, col, !fill);
    CGFloat pattern[] = {MAX(width * 3, 4), MAX(width * 1.7, 3)};
    if (style == 2) {
        pattern[0] = 0.1;
        pattern[1] = MAX(3, width * 2.1);
    }
    if (style) CGContextSetLineDash(c, 0, pattern, 2);
    CGContextSetLineWidth(c, MAX(width, 0.15));
    CGContextBeginPath(c);
    CGContextMoveToPoint(c, pts[0].x, pts[0].y);
    if (n == 1) CGContextAddLineToPoint(c, pts[0].x + .001, pts[0].y);
    for (size_t i = 1; i < n; ++i)
        CGContextAddLineToPoint(c, pts[i].x, pts[i].y);
    if (fill) {
        CGContextClosePath(c);
        CGContextFillPath(c);
    } else
        CGContextStrokePath(c);
    if (style) CGContextSetLineDash(c, 0, NULL, 0);
}

// Core Text 自动回退苹方及彩色表情。使用排版框宽度截尾，避免长文件名溢出到旁边的点击区。
void cr_text(void *ctx, const char *label, CRRect rect, int32_t size, uint32_t col, bool bold, bool center) {
    @autoreleasepool {
        if (!label || !*label || rect.w <= 0 || rect.h <= 0 || size <= 0) return;
        CGContextRef c = ctx;
        NSString *s = CRString(label);
        if (s.length > 4096) s = [s substringToIndex:[s rangeOfComposedCharacterSequenceAtIndex:4095].location];
        NSRange end = [s rangeOfCharacterFromSet:NSCharacterSet.newlineCharacterSet];
        if (end.location != NSNotFound) s = [s substringToIndex:end.location];
        if (!s.length) return;
        CTFontRef face = CTFontCreateUIFontForLanguage(bold ? kCTFontUIFontEmphasizedSystem : kCTFontUIFontSystem, size,
                                                       CFSTR("zh-Hans"));
        if (!face) return;
        NSDictionary *attrs = @{
            (__bridge id)kCTFontAttributeName : (__bridge id)face,
            (__bridge id)kCTForegroundColorFromContextAttributeName : @YES
        };
        NSAttributedString *text = [[NSAttributedString alloc] initWithString:s attributes:attrs];
        CTLineRef line = CTLineCreateWithAttributedString((__bridge CFAttributedStringRef)text);
        CGFloat ascent, descent;
        double w = CTLineGetTypographicBounds(line, &ascent, &descent, NULL);
        if (w > rect.w + 1 && rect.w > size * 1.15) {
            NSAttributedString *token = [[NSAttributedString alloc] initWithString:@"…" attributes:attrs];
            CTLineRef dots = CTLineCreateWithAttributedString((__bridge CFAttributedStringRef)token);
            CTLineRef shortLine = CTLineCreateTruncatedLine(line, rect.w, kCTLineTruncationEnd, dots);
            CFRelease(dots);
            if (shortLine) {
                CFRelease(line);
                line = shortLine;
                w = CTLineGetTypographicBounds(line, &ascent, &descent, NULL);
            }
        }
        CGContextSaveGState(c);
        CGContextClipToRect(c, CRBox(rect));
        CRColor(c, col, false);
        CGFloat x = rect.x + (center ? MAX(0, (rect.w - w) * .5) : 0);
        CGFloat y = rect.y + (rect.h + ascent - descent) * .5;
        CGContextTranslateCTM(c, x, y);
        CGContextScaleCTM(c, 1, -1);
        CGContextSetTextMatrix(c, CGAffineTransformIdentity);
        CGContextSetTextPosition(c, 0, 0);
        CTLineDraw(line, c);
        CGContextRestoreGState(c);
        CFRelease(line);
        CFRelease(face);
    }
}
void cr_blit(void *ctx, void *src, CRRect part, CRRect dst, CRRect clip) {
    if (part.w < 1 || part.h < 1 || dst.w < 1 || dst.h < 1 || clip.w < 1 || clip.h < 1) return;
    CGContextRef c = ctx, s = src;
    // 图集只读对应单元。为每个小挂饰复制整张图集会拖慢连续拖动。
    if (part.x < 0 || part.y < 0 || (size_t)part.x + part.w > CGBitmapContextGetWidth(s) ||
        (size_t)part.y + part.h > CGBitmapContextGetHeight(s))
        return;
    CGImageRef atlas =
        CRCreateImage(CGBitmapContextGetData(s), (int)CGBitmapContextGetWidth(s), (int)CGBitmapContextGetHeight(s));
    if (!atlas) return;
    CGImageRef image = CGImageCreateWithImageInRect(atlas, CRBox(part));
    CGImageRelease(atlas);
    if (!image) return;
    CGContextSaveGState(c);
    CGContextClipToRect(c, CRBox(clip));
    CGContextTranslateCTM(c, dst.x, dst.y + dst.h);
    CGContextScaleCTM(c, 1, -1);
    CGContextDrawImage(c, CGRectMake(0, 0, dst.w, dst.h), image);
    CGContextRestoreGState(c);
    CGImageRelease(image);
}
NSData *CRImageData(CGImageRef image, int kind, int quality) {
    if (!image) return nil;
    NSString *type = kind == 1 ? UTTypeJPEG.identifier : kind == 2 ? UTTypeBMP.identifier : UTTypePNG.identifier;
    NSMutableData *out = [NSMutableData data];
    CGImageDestinationRef dest =
        CGImageDestinationCreateWithData((__bridge CFMutableDataRef)out, (__bridge CFStringRef)type, 1, NULL);
    if (!dest) return nil;
    NSDictionary *opt = kind == 1
                            ? @{(__bridge NSString *)kCGImageDestinationLossyCompressionQuality : @(quality / 100.)}
                            : @{};
    CGImageDestinationAddImage(dest, image, (__bridge CFDictionaryRef)opt);
    bool ok = CGImageDestinationFinalize(dest);
    CFRelease(dest);
    return ok ? out : nil;
}
CRBytes cr_encode(void *ctx, int32_t kind, uint32_t quality) {
    @autoreleasepool {
        CGImageRef image = CGBitmapContextCreateImage(ctx);
        CRBytes result = CRData(CRImageData(image, kind, quality));
        if (image) CGImageRelease(image);
        return result;
    }
}
static CGImageSourceRef CRSource(const uint8_t *p, size_t n) CF_RETURNS_RETAINED;
static CGImageSourceRef CRSource(const uint8_t *p, size_t n) {
    if (!n || !p) return NULL;
    CFDataRef bytes = CFDataCreateWithBytesNoCopy(NULL, p, n, kCFAllocatorNull);
    if (!bytes) return NULL;
    CGImageSourceRef src = CGImageSourceCreateWithData(bytes, NULL);
    CFRelease(bytes);
    return src;
}
CRBytes cr_decode(const uint8_t *p, size_t n, uint64_t max, int32_t max_side, CRRect *r, size_t frame) {
    @autoreleasepool {
        CGImageSourceRef src = CRSource(p, n);
        if (!src) return (CRBytes){0};
        CRBytes data = {0};
        if (frame >= CGImageSourceGetCount(src)) {
            CFRelease(src);
            return data;
        }
        NSDictionary *props = CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(src, frame, NULL));
        uint64_t w = [props[(__bridge NSString *)kCGImagePropertyPixelWidth] unsignedLongLongValue];
        uint64_t h = [props[(__bridge NSString *)kCGImagePropertyPixelHeight] unsignedLongLongValue];
        if (!w || !h || w > 32768 || h > 32768 || w * h > max || max_side <= 0) {
            CFRelease(src);
            return data;
        }
        CGImageRef img = NULL;
        if (w > max_side || h > max_side) {
            NSDictionary *opt = @{
                (__bridge id)kCGImageSourceCreateThumbnailFromImageAlways : @YES,
                (__bridge id)kCGImageSourceCreateThumbnailWithTransform : @YES,
                (__bridge id)kCGImageSourceThumbnailMaxPixelSize : @(max_side)
            };
            img = CGImageSourceCreateThumbnailAtIndex(src, frame, (__bridge CFDictionaryRef)opt);
        } else {
            img = CGImageSourceCreateImageAtIndex(src, frame, NULL);
        }
        CFRelease(src);
        if (!img) return data;
        size_t tw = CGImageGetWidth(img), th = CGImageGetHeight(img);
        if (tw > 0 && th > 0 && tw <= 32768 && th <= 32768 && tw * th <= max) {
            uint32_t *buf = calloc(tw * th, 4);
            CGContextRef c = buf ? CRBitmap(buf, tw, th) : NULL;
            if (c) {
                CGContextSetBlendMode(c, kCGBlendModeCopy);
                CGContextDrawImage(c, CGRectMake(0, 0, tw, th), img);
                CGContextRelease(c);
                *r = (CRRect){(int32_t)w, (int32_t)h, (int32_t)tw, (int32_t)th};
                data = (CRBytes){(uint8_t *)buf, tw * th * 4};
            } else
                free(buf);
        }
        CGImageRelease(img);
        return data;
    }
}
CRBytes cr_gif(const uint8_t *p, size_t n) {
    @autoreleasepool {
        CGImageSourceRef src = CRSource(p, n);
        if (!src) return (CRBytes){0};
        size_t count = CGImageSourceGetCount(src);
        if (count < 2 || count > 8000) {
            CFRelease(src);
            return (CRBytes){0};
        }
        NSMutableData *time = [NSMutableData dataWithLength:count * 4];
        for (size_t i = 0; i < count; i++)
            @autoreleasepool {
                NSDictionary *prop = CFBridgingRelease(CGImageSourceCopyPropertiesAtIndex(src, i, NULL));
                NSDictionary *gif = prop[(__bridge id)kCGImagePropertyGIFDictionary];
                NSNumber *delay = gif[(__bridge id)kCGImagePropertyGIFUnclampedDelayTime]
                                      ?: gif[(__bridge id)kCGImagePropertyGIFDelayTime];
                ((uint32_t *)time.mutableBytes)[i] = delay ? MAX(20, MIN(60000, round(delay.doubleValue * 1000))) : 100;
            }
        CFRelease(src);
        return CRData(time);
    }
}
CRBytes cr_pdf(const char *s, size_t page, size_t *count) {
    @autoreleasepool {
        NSURL *url = [NSURL fileURLWithPath:CRString(s)];
        CGPDFDocumentRef doc = CGPDFDocumentCreateWithURL((__bridge CFURLRef)url);
        if (!doc) return (CRBytes){0};
        *count = CGPDFDocumentGetNumberOfPages(doc);
        if (!*count || !CGPDFDocumentIsUnlocked(doc)) {
            CGPDFDocumentRelease(doc);
            return (CRBytes){0};
        }
        CGPDFPageRef sheet = CGPDFDocumentGetPage(doc, MIN(page + 1, *count));
        CGRect box = sheet ? CGPDFPageGetBoxRect(sheet, kCGPDFCropBox) : CGRectZero;
        if (!sheet || box.size.width < 1 || box.size.height < 1) {
            CGPDFDocumentRelease(doc);
            return (CRBytes){0};
        }
        double k = MIN(1024. / box.size.width, 1240. / box.size.height);
        size_t w = MAX(1, round(k * box.size.width)), h = MAX(1, round(k * box.size.height));
        CGContextRef c = CRBitmap(NULL, w, h);
        if (!c) {
            CGPDFDocumentRelease(doc);
            return (CRBytes){0};
        }
        CGRect r = CGRectMake(0, 0, w, h);
        CGContextSetRGBFillColor(c, 1, 1, 1, 1);
        CGContextFillRect(c, r);
        CGContextConcatCTM(c, CGPDFPageGetDrawingTransform(sheet, kCGPDFCropBox, r, 0, true));
        CGContextDrawPDFPage(c, sheet);
        CGPDFDocumentRelease(doc);
        CRBytes bytes = cr_encode(c, 0, 100);
        CGContextRelease(c);
        return bytes;
    }
}
// NSWorkspace 返回的 NSImage 可能懒加载系统图标及外观。只在主线程访问它，交给后台的只有独立像素数据。
static NSData *CRFileIcon(NSString *name) {
    NSImage *image = [NSWorkspace.sharedWorkspace iconForFile:name];
    NSRect r = NSMakeRect(0, 0, 128, 128);
    return CRImageData([image CGImageForProposedRect:&r context:nil hints:nil], 0, 100);
}
CRBytes cr_icon(const char *path) {
    @autoreleasepool {
        NSString *name = CRString(path);
        if (NSThread.isMainThread) return CRData(CRFileIcon(name));
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        __block NSData *data;
        dispatch_async(dispatch_get_main_queue(), ^{
            data = CRFileIcon(name);
            dispatch_semaphore_signal(done);
        });
        // 弹出模态框及应用退出时主循环可能暂停，绝不让图标任务无限等主线程。
        if (!CRCallOnMainAndWait(done, 2)) return (CRBytes){0};
        return CRData(data);
    }
}
CRBytes cr_cursor(int32_t *x, int32_t *y) {
    @autoreleasepool {
        NSCursor *cursor = NSCursor.currentSystemCursor ?: NSCursor.arrowCursor;
        CGFloat scale = NSScreen.mainScreen.backingScaleFactor ?: 1;
        cr_cursor_at(x, y);
        *x -= round(cursor.hotSpot.x * scale);
        *y -= round(cursor.hotSpot.y * scale);
        return CRData(CRImageData([cursor.image CGImageForProposedRect:NULL context:nil hints:nil], 0, 100));
    }
}
bool cr_print(void *win, void *ctx) {
    @autoreleasepool {
        CGImageRef cg = CGBitmapContextCreateImage(ctx);
        if (!cg) return false;
        NSImage *image = [[NSImage alloc] initWithCGImage:cg size:NSZeroSize];
        CGImageRelease(cg);
        NSImageView *view = [NSImageView imageViewWithImage:image];
        view.frame = (NSRect){NSZeroPoint, image.size};
        NSPrintInfo *info = [NSPrintInfo.sharedPrintInfo copy];
        info.horizontalPagination = NSPrintingPaginationModeFit;
        info.verticalPagination = NSPrintingPaginationModeFit;
        return [[NSPrintOperation printOperationWithView:view printInfo:info] runOperation];
    }
}

// Vision 返回归一化左下角坐标。转换成选区像素，继续由共享表格、检索与脱敏流程处理。
CRBytes cr_ocr(const uint32_t *pixels, int32_t w, int32_t h) {
    @autoreleasepool {
        CGImageRef image = CRCreateImage(pixels, w, h);
        if (!image) return (CRBytes){0};
        VNRecognizeTextRequest *request = [VNRecognizeTextRequest new];
        request.recognitionLevel = VNRequestTextRecognitionLevelAccurate;
        request.recognitionLanguages = @[ @"zh-Hans", @"en-US", @"zh-Hant" ];
        request.usesLanguageCorrection = YES;
        VNImageRequestHandler *handler = [[VNImageRequestHandler alloc] initWithCGImage:image options:@{}];
        NSError *err = nil;
        BOOL ok = [handler performRequests:@[ request ] error:&err];
        CGImageRelease(image);
        if (!ok) return (CRBytes){0};
        NSMutableArray *rows = [NSMutableArray array];
        for (VNRecognizedTextObservation *item in request.results) {
            VNRecognizedText *candidate = [item topCandidates:1].firstObject;
            NSString *s = candidate.string;
            if (!s.length) continue;
            NSMutableArray *words = [NSMutableArray array];
            NSRegularExpression *pattern = [NSRegularExpression regularExpressionWithPattern:@"\\S+"
                                                                                     options:0
                                                                                       error:NULL];
            for (NSTextCheckingResult *part in [pattern matchesInString:s options:0 range:NSMakeRange(0, s.length)]) {
                VNRectangleObservation *detail = [candidate boundingBoxForRange:part.range error:NULL];
                CGRect box = detail ? detail.boundingBox : item.boundingBox;
                [words addObject:@{
                    @"text" : [s substringWithRange:part.range],
                    @"x" : @(MAX(0, (int)round(box.origin.x * w))),
                    @"y" : @(MAX(0, (int)round((1 - CGRectGetMaxY(box)) * h))),
                    @"w" : @(MAX(1, (int)round(box.size.width * w))),
                    @"h" : @(MAX(1, (int)round(box.size.height * h)))
                }];
            }
            [rows addObject:@{@"text" : s, @"words" : words}];
        }
        return CRJSON(rows);
    }
}
