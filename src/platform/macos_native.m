#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#import <Foundation/Foundation.h>
#import <PDFKit/PDFKit.h>
#import <Security/Security.h>
#import <Vision/Vision.h>
#include <dispatch/dispatch.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

static char *dup_nsstring(NSString *s) {
    if (!s) {
        return strdup("");
    }
    const char *utf8 = [s UTF8String];
    if (!utf8) {
        return strdup("");
    }
    return strdup(utf8);
}

void papersail_macos_free_str(char *p) {
    free(p);
}

char *papersail_macos_ocr_languages(void) {
    @autoreleasepool {
        NSArray<NSString *> *langs = nil;
        NSError *err = nil;
        if (@available(macOS 13.0, *)) {
            langs = [VNRecognizeTextRequest
                supportedRecognitionLanguagesForTextRecognitionLevel:VNRequestTextRecognitionLevelAccurate
                                                          revision:VNRecognizeTextRequestRevision3
                                                             error:&err];
        }
        if (!langs || langs.count == 0) {
            err = nil;
            VNRecognizeTextRequest *req = [[VNRecognizeTextRequest alloc] init];
            req.recognitionLevel = VNRequestTextRecognitionLevelAccurate;
            langs = [req supportedRecognitionLanguagesAndReturnError:&err];
        }
        if (!langs) {
            return dup_nsstring(@"");
        }
        NSLocale *locale = [NSLocale currentLocale];
        NSMutableString *out = [NSMutableString string];
        for (NSString *tag in langs) {
            NSString *display = [locale localizedStringForLocaleIdentifier:tag];
            if (!display || display.length == 0) {
                display = tag;
            }
            NSString *cleanTag = [[tag stringByReplacingOccurrencesOfString:@"\t" withString:@" "]
                stringByReplacingOccurrencesOfString:@"\n" withString:@" "];
            NSString *cleanDisplay = [[display stringByReplacingOccurrencesOfString:@"\t" withString:@" "]
                stringByReplacingOccurrencesOfString:@"\n" withString:@" "];
            [out appendFormat:@"%@\t%@\n", cleanTag, cleanDisplay];
        }
        return dup_nsstring(out);
    }
}

int papersail_macos_ocr_bgra(
    uint32_t width,
    uint32_t height,
    const uint8_t *bgra,
    size_t len,
    const char *lang_tag,
    char **out_text,
    char **out_err
) {
    if (out_text) *out_text = NULL;
    if (out_err) *out_err = NULL;
    if (!bgra || width == 0 || height == 0 || len < (size_t)width * (size_t)height * 4) {
        if (out_err) *out_err = dup_nsstring(@"Invalid bitmap buffer for Vision OCR.");
        return -1;
    }

    @autoreleasepool {
        NSData *data = [NSData dataWithBytes:bgra length:len];
        CGDataProviderRef provider = CGDataProviderCreateWithCFData((__bridge CFDataRef)data);
        if (!provider) {
            if (out_err) *out_err = dup_nsstring(@"Could not create CGDataProvider.");
            return -1;
        }
        CGColorSpaceRef colorSpace = CGColorSpaceCreateDeviceRGB();
        CGBitmapInfo bitmapInfo = (CGBitmapInfo)kCGImageAlphaNoneSkipFirst | kCGBitmapByteOrder32Little;
        CGImageRef image = CGImageCreate(
            width,
            height,
            8,
            32,
            (size_t)width * 4,
            colorSpace,
            bitmapInfo,
            provider,
            NULL,
            false,
            kCGRenderingIntentDefault
        );
        CGColorSpaceRelease(colorSpace);
        CGDataProviderRelease(provider);
        if (!image) {
            if (out_err) *out_err = dup_nsstring(@"Could not create CGImage from BGRA buffer.");
            return -1;
        }

        __block NSMutableArray<NSString *> *lines = [NSMutableArray array];
        __block NSError *reqErr = nil;

        VNRecognizeTextRequest *request = [[VNRecognizeTextRequest alloc]
            initWithCompletionHandler:^(VNRequest *req, NSError *error) {
                if (error) {
                    reqErr = error;
                    return;
                }
                for (VNRecognizedTextObservation *obs in req.results) {
                    VNRecognizedText *top = [[obs topCandidates:1] firstObject];
                    if (top && top.string.length > 0) {
                        [lines addObject:top.string];
                    }
                }
            }];
        request.recognitionLevel = VNRequestTextRecognitionLevelAccurate;
        request.usesLanguageCorrection = YES;
        if (lang_tag && lang_tag[0] != '\0') {
            NSString *tag = [NSString stringWithUTF8String:lang_tag];
            if (tag && tag.length > 0) {
                request.recognitionLanguages = @[ tag ];
            }
        } else if (@available(macOS 13.0, *)) {
            request.automaticallyDetectsLanguage = YES;
        }

        VNImageRequestHandler *handler = [[VNImageRequestHandler alloc] initWithCGImage:image options:@{}];
        NSError *performErr = nil;
        BOOL ok = [handler performRequests:@[ request ] error:&performErr];
        CGImageRelease(image);

        if (!ok || reqErr || performErr) {
            NSError *err = reqErr ? reqErr : performErr;
            if (out_err) {
                *out_err = dup_nsstring(err ? err.localizedDescription : @"Vision OCR failed.");
            }
            return -1;
        }

        NSString *joined = [lines componentsJoinedByString:@"\n"];
        if (out_text) {
            *out_text = dup_nsstring(joined);
        }
        return 0;
    }
}

static void run_on_main_sync(void (^block)(void)) {
    if ([NSThread isMainThread]) {
        block();
    } else {
        dispatch_sync(dispatch_get_main_queue(), block);
    }
}

int papersail_macos_print_pdf(
    const char *pdf_path,
    const char *job_title,
    int actual_size,
    char **out_err
) {
    if (out_err) *out_err = NULL;
    if (!pdf_path || pdf_path[0] == '\0') {
        if (out_err) *out_err = dup_nsstring(@"Empty PDF path.");
        return -1;
    }
    NSString *pathStr = [NSString stringWithUTF8String:pdf_path];
    if (!pathStr || pathStr.length == 0) {
        if (out_err) *out_err = dup_nsstring(@"Invalid UTF-8 in PDF path.");
        return -1;
    }
    NSString *titleStr = job_title ? [NSString stringWithUTF8String:job_title] : @"PaperSail";
    if (!titleStr) {
        titleStr = @"PaperSail";
    }

    __block int status = -1;
    __block char *errStr = NULL;

    run_on_main_sync(^{
        @autoreleasepool {
            NSURL *url = [NSURL fileURLWithPath:pathStr];
            PDFDocument *doc = [[PDFDocument alloc] initWithURL:url];
            if (!doc) {
                errStr = dup_nsstring(@"Could not load PDF document for printing.");
                status = -1;
                return;
            }
            NSPrintInfo *printInfo = [[NSPrintInfo sharedPrintInfo] copy];
            PDFPrintScalingMode scaling = actual_size ? kPDFPrintPageScaleNone : kPDFPrintPageScaleToFit;
            NSPrintOperation *op = [doc printOperationForPrintInfo:printInfo
                                                       scalingMode:scaling
                                                        autoRotate:YES];
            if (!op) {
                errStr = dup_nsstring(@"Could not create print operation.");
                status = -1;
                return;
            }
            op.showsPrintPanel = YES;
            op.showsProgressPanel = YES;
            if (titleStr && titleStr.length > 0) {
                op.jobTitle = titleStr;
            }
            BOOL ran = [op runOperation];
            status = ran ? 1 : 0;
        }
    });

    if (out_err && errStr) {
        *out_err = errStr;
    } else if (errStr) {
        free(errStr);
    }
    return status;
}

int papersail_macos_keychain_get_or_create(
    const char *service,
    const char *account,
    uint8_t out_key[32],
    char **out_err
) {
    if (out_err) *out_err = NULL;
    if (!service || !account || !out_key) {
        if (out_err) *out_err = dup_nsstring(@"Invalid Keychain arguments.");
        return -1;
    }

    @autoreleasepool {
        NSString *svc = [NSString stringWithUTF8String:service];
        NSString *acct = [NSString stringWithUTF8String:account];
        if (!svc || !acct) {
            if (out_err) *out_err = dup_nsstring(@"Invalid UTF-8 in Keychain arguments.");
            return -1;
        }
        NSDictionary *query = @{
            (__bridge id)kSecClass : (__bridge id)kSecClassGenericPassword,
            (__bridge id)kSecAttrService : svc,
            (__bridge id)kSecAttrAccount : acct,
            (__bridge id)kSecReturnData : @YES,
            (__bridge id)kSecMatchLimit : (__bridge id)kSecMatchLimitOne,
        };
        CFTypeRef result = NULL;
        OSStatus st = SecItemCopyMatching((__bridge CFDictionaryRef)query, &result);
        if (st == errSecSuccess && result != NULL) {
            NSData *data = (__bridge_transfer NSData *)result;
            if (data.length == 32) {
                memcpy(out_key, data.bytes, 32);
                return 0;
            }
            // Unexpected length; replace item below.
            NSDictionary *delQuery = @{
                (__bridge id)kSecClass : (__bridge id)kSecClassGenericPassword,
                (__bridge id)kSecAttrService : svc,
                (__bridge id)kSecAttrAccount : acct,
            };
            SecItemDelete((__bridge CFDictionaryRef)delQuery);
        } else if (st != errSecItemNotFound) {
            if (out_err) {
                *out_err = dup_nsstring([NSString stringWithFormat:@"SecItemCopyMatching failed (%d)", (int)st]);
            }
            return -1;
        }

        uint8_t secret[32];
        if (SecRandomCopyBytes(kSecRandomDefault, sizeof(secret), secret) != errSecSuccess) {
            if (out_err) *out_err = dup_nsstring(@"SecRandomCopyBytes failed.");
            return -1;
        }
        NSData *secretData = [NSData dataWithBytes:secret length:sizeof(secret)];
        NSDictionary *addQuery = @{
            (__bridge id)kSecClass : (__bridge id)kSecClassGenericPassword,
            (__bridge id)kSecAttrService : svc,
            (__bridge id)kSecAttrAccount : acct,
            (__bridge id)kSecValueData : secretData,
            (__bridge id)kSecAttrAccessible : (__bridge id)kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
        };
        OSStatus addSt = SecItemAdd((__bridge CFDictionaryRef)addQuery, NULL);
        if (addSt == errSecDuplicateItem) {
            CFTypeRef retry = NULL;
            OSStatus retrySt = SecItemCopyMatching((__bridge CFDictionaryRef)query, &retry);
            if (retrySt == errSecSuccess && retry != NULL) {
                NSData *data = (__bridge_transfer NSData *)retry;
                if (data.length == 32) {
                    memcpy(out_key, data.bytes, 32);
                    return 0;
                }
            }
            if (out_err) {
                *out_err = dup_nsstring([NSString stringWithFormat:@"Keychain read after duplicate failed (%d)", (int)retrySt]);
            }
            return -1;
        }
        if (addSt != errSecSuccess) {
            if (out_err) {
                *out_err = dup_nsstring([NSString stringWithFormat:@"SecItemAdd failed (%d)", (int)addSt]);
            }
            return -1;
        }
        memcpy(out_key, secret, 32);
        return 0;
    }
}

void papersail_macos_alert(const char *title, const char *message) {
    NSString *t = title ? [NSString stringWithUTF8String:title] : @"PaperSail";
    if (!t) {
        t = @"PaperSail";
    }
    NSString *m = message ? [NSString stringWithUTF8String:message] : @"";
    if (!m) {
        m = @"";
    }
    run_on_main_sync(^{
        @autoreleasepool {
            NSAlert *alert = [[NSAlert alloc] init];
            alert.alertStyle = NSAlertStyleCritical;
            alert.messageText = t;
            alert.informativeText = m;
            [alert addButtonWithTitle:@"OK"];
            [alert runModal];
        }
    });
}
