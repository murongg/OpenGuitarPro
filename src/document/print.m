#import <AppKit/AppKit.h>
#import <PDFKit/PDFKit.h>

int ogp_print(const unsigned char *bytes, size_t length) {
    @autoreleasepool {
        if (![NSThread isMainThread]) return -1;
        PDFDocument *document = [[PDFDocument alloc] initWithData:[NSData dataWithBytes:bytes length:length]];
        NSPrintOperation *job = [document printOperationForPrintInfo:[NSPrintInfo.sharedPrintInfo copy]
                                                        scalingMode:kPDFPrintPageScaleToFit
                                                         autoRotate:YES];
        if (!job) return -1;
        job.showsPrintPanel = YES;
        return [job runOperation] ? 1 : 0;
    }
}
