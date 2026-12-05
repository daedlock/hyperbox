#include "dock.h"

#include <QtCore/QString>

#import <AppKit/AppKit.h>

void hyperbox_app_set_dock_badge(const QString &label)
{
    NSString *text = label.isEmpty() ? nil : label.toNSString();
    [[NSApp dockTile] setBadgeLabel:text];
}
