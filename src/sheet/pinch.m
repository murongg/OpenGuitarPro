#import <AppKit/AppKit.h>

@interface OGPDocuments : NSObject
@property(nonatomic) void (*send)(const char *);
@end

@implementation OGPDocuments
- (void)openDocuments:(NSAppleEventDescriptor *)event reply:(NSAppleEventDescriptor *)reply {
    NSAppleEventDescriptor *items = [event paramDescriptorForKeyword:keyDirectObject];
    for (NSInteger i = 1; i <= items.numberOfItems; i++) {
        NSURL *url = [[items descriptorAtIndex:i] coerceToDescriptorType:typeFileURL].fileURLValue;
        if (url.isFileURL && url.fileSystemRepresentation) self.send(url.fileSystemRepresentation);
    }
}
- (void)quit:(id)sender {
    self.send(NULL);
}
@end

void ogp_watch_pinch(void (*magnify)(double, double, double), void (*send)(const char *)) {
    static OGPDocuments *documents;
    documents = [OGPDocuments new];
    documents.send = send;
    [NSNotificationCenter.defaultCenter addObserverForName:NSApplicationWillFinishLaunchingNotification
        object:nil queue:nil usingBlock:^(__unused NSNotification *note) {
            [NSAppleEventManager.sharedAppleEventManager setEventHandler:documents
                andSelector:@selector(openDocuments:reply:) forEventClass:kCoreEventClass andEventID:kAEOpenDocuments];
        }];
    [NSNotificationCenter.defaultCenter addObserverForName:NSApplicationDidFinishLaunchingNotification
        object:nil queue:nil usingBlock:^(__unused NSNotification *note) {
            // winit builds its menu during this notification, possibly after our observer.
            dispatch_async(dispatch_get_main_queue(), ^{
                for (NSMenuItem *item in NSApp.mainMenu.itemArray.firstObject.submenu.itemArray) {
                    if (item.action == @selector(terminate:)) {
                        item.target = documents;
                        item.action = @selector(quit:);
                    }
                }
            });
        }];
    dispatch_async(dispatch_get_main_queue(), ^{
        [NSEvent addLocalMonitorForEventsMatchingMask:NSEventMaskMagnify handler:^NSEvent *(NSEvent *event) {
            NSView *view = event.window.contentView;
            if (view && event.window == NSApp.mainWindow && event.magnification != 0) {
                NSPoint p = [view convertPoint:event.locationInWindow fromView:nil];
                // Iced uses logical points from the top left, including on Retina displays.
                magnify(p.x, view.isFlipped ? p.y : NSHeight(view.bounds) - p.y, event.magnification);
            }
            return event;
        }];
    });
}
