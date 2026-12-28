// Simulate winit installing its menu at the end of the launch notification.
#import <AppKit/AppKit.h>
#include <assert.h>

extern void ogp_watch_pinch(void (*)(double, double, double), void (*)(const char *));
static BOOL requested;
static void receive(const char *path) { requested = path == NULL; }

int main(void) {
    @autoreleasepool {
        [NSApplication sharedApplication];
        ogp_watch_pinch(NULL, receive);
        [NSNotificationCenter.defaultCenter postNotificationName:NSApplicationDidFinishLaunchingNotification object:NSApp];
        NSMenu *menu = [NSMenu new];
        NSMenuItem *root = [NSMenuItem new];
        [menu addItem:root];
        root.submenu = [NSMenu new];
        NSMenuItem *quit = [root.submenu addItemWithTitle:@"Quit" action:@selector(terminate:) keyEquivalent:@"q"];
        NSApp.mainMenu = menu;
        dispatch_async(dispatch_get_main_queue(), ^{
            assert(quit.target && quit.action != @selector(terminate:));
            [NSApp sendAction:quit.action to:quit.target from:quit];
            assert(requested);
            exit(0);
        });
        CFRunLoopRun();
        return 1;
    }
}
