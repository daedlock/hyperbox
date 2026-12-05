#include "menubar.h"

#include <optional>

#include <QtCore/QDebug>
#include <QtCore/QString>

#import <AppKit/AppKit.h>

namespace {
// Rust's handler of the choices (menubar.rs: on_action).
std::optional<rust::Fn<void(std::uint8_t)>> onAction;
} // namespace

// The menu's target: each item reports its tag (the choice's number in menubar.rs) to Rust.
@interface HyperboxMenuBarTarget : NSObject
- (void)choose:(NSMenuItem *)item;
@end

@implementation HyperboxMenuBarTarget
- (void)choose:(NSMenuItem *)item
{
    if (onAction)
        (*onAction)(static_cast<std::uint8_t>(item.tag));
}
@end

namespace {
NSStatusItem *statusItem = nil;
NSMenuItem *stateItem = nil;
HyperboxMenuBarTarget *target = nil;

NSMenuItem *menuItem(const QString &title, NSInteger tag, NSString *key)
{
    NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:title.toNSString() action:@selector(choose:) keyEquivalent:key];
    item.tag = tag;
    item.target = target;
    return item;
}

NSData *data(rust::Slice<const std::uint8_t> bytes)
{
    return [NSData dataWithBytes:bytes.data() length:bytes.size()];
}
} // namespace

void hyperbox_app_menubar_start(const QString &title, const QString &open, const QString &compose,
                                const QString &quit, rust::Fn<void(std::uint8_t)> action)
{
    if (statusItem)
        return;
    onAction = action;
    target = [HyperboxMenuBarTarget new];
    statusItem = [[NSStatusBar systemStatusBar] statusItemWithLength:NSSquareStatusItemLength];
    statusItem.button.toolTip = title.toNSString();
    // The tags are the choices' numbers in menubar.rs: OPEN, COMPOSE, QUIT.
    NSMenu *menu = [NSMenu new];
    // The inbox state heads the menu: a section header where macOS has them (14 and later).
    if (@available(macOS 14.0, *))
        stateItem = [NSMenuItem sectionHeaderWithTitle:@""];
    else
        stateItem = [[NSMenuItem alloc] initWithTitle:@"" action:nil keyEquivalent:@""];
    stateItem.enabled = NO;
    [menu addItem:stateItem];
    [menu addItem:menuItem(open, 0, @"")];
    [menu addItem:menuItem(compose, 1, @"n")];
    [menu addItem:[NSMenuItem separatorItem]];
    [menu addItem:menuItem(quit, 2, @"q")];
    menu.autoenablesItems = NO;
    statusItem.menu = menu;
    // The Dock menu offers New Message too, so it stays one click away when the person hides the
    // menu bar item (Apple's guidelines: do not rely on a menu bar extra alone). Qt's application
    // delegate answers applicationDockMenu: with this menu.
    NSMenu *dock = [NSMenu new];
    dock.autoenablesItems = NO;
    [dock addItem:menuItem(compose, 1, @"")];
    id delegate = NSApp.delegate;
    if ([delegate respondsToSelector:@selector(setDockMenu:)])
        [delegate performSelector:@selector(setDockMenu:) withObject:dock];
    else
        qWarning("no Dock menu: Qt's application delegate has no setDockMenu:");
}

void hyperbox_app_menubar_set_visible(bool visible)
{
    if (statusItem)
        statusItem.visible = visible;
}

void hyperbox_app_menubar_show(rust::Slice<const std::uint8_t> image, rust::Slice<const std::uint8_t> image2x,
                               const QString &state, const QString &description)
{
    if (!statusItem)
        return;
    // One image with a 1x and a 2x representation, both 18 pt: the pixel-drawn 1x keeps the
    // paper's diamond sharp on a 1x display. A template image: macOS tints it for the bar.
    NSImage *glyph = [[NSImage alloc] initWithSize:NSMakeSize(18, 18)];
    for (NSData *png : {data(image), data(image2x)}) {
        NSBitmapImageRep *rep = [NSBitmapImageRep imageRepWithData:png];
        rep.size = NSMakeSize(18, 18);
        [glyph addRepresentation:rep];
    }
    [glyph setTemplate:YES];
    glyph.accessibilityDescription = description.toNSString();
    statusItem.button.image = glyph;
    statusItem.button.toolTip = description.toNSString();
    stateItem.title = state.toNSString();
}
