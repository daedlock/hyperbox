#include "dock.h"

#include <QtCore/QString>

#import <AppKit/AppKit.h>

// AppKit objects here are owned under ARC only (build.rs sets -fobjc-arc).
#if !__has_feature(objc_arc)
#error "build with -fobjc-arc"
#endif

void hyperbox_app_set_dock_badge(const QString &label)
{
    NSString *text = label.isEmpty() ? nil : label.toNSString();
    [[NSApp dockTile] setBadgeLabel:text];
}

void hyperbox_app_register_with_appkit()
{
    [NSApplication sharedApplication];
    [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
    [NSApp finishLaunching];
}
