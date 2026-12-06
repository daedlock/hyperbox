#include "dock.h"

#include <QtCore/QString>

#import <AppKit/AppKit.h>

#if !__has_feature(objc_arc)
#error "dock.mm is Objective-C++ under ARC, as every AppKit file of the app (crates/app/build.rs)"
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
