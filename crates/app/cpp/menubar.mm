#include "menubar.h"

#include <optional>

#include <QtCore/QCoreApplication>
#include <QtCore/QDebug>
#include <QtCore/QString>

#import <AppKit/AppKit.h>

// AppKit objects here are owned under ARC only (build.rs sets -fobjc-arc).
#if !__has_feature(objc_arc)
#error "build with -fobjc-arc"
#endif


// Qt's application delegate takes the Dock menu, and a delegate it forwards AppKit's messages
// to, through these messages.
@protocol HyperboxQtDelegate
- (void)setDockMenu:(NSMenu *)menu;
- (void)setReflectionDelegate:(NSObject<NSApplicationDelegate> *)delegate;
@end

namespace {
// Rust's handler of the choices (menubar.rs: on_action).
std::optional<rust::Fn<void(std::uint8_t)>> onAction;
} // namespace

namespace {
// The choices' numbers in menubar.rs: OPEN, COMPOSE, QUIT, and the removal of the item by the
// person (REMOVED), which is not a menu item.
constexpr std::uint8_t openChoice = 0;
constexpr std::uint8_t composeChoice = 1;
constexpr std::uint8_t quitChoice = 2;
constexpr std::uint8_t removedChoice = 3;
// True while Hyperbox itself shows or hides the item, so only the person's removal reports.
bool settingVisible = false;
} // namespace

// AppKit's request to end the app: the Dock menu's Quit, `tell application … to quit`, a logout.
// Qt's delegate forwards it here and, without this, would call QCoreApplication::quit(), which
// the main window refuses while Hyperbox runs in the background (the menu bar item): the window
// hid and the app stayed. The request is the Quit choice instead, so Hyperbox runs its own quit
// (the question about unsent mail, the drafts, then the end), and AppKit is told to wait: the
// app ends by itself.
@interface HyperboxTerminateDelegate : NSObject <NSApplicationDelegate>
@end

@implementation HyperboxTerminateDelegate
- (NSApplicationTerminateReply)applicationShouldTerminate:(NSApplication *)sender
{
    if (onAction)
        (*onAction)(quitChoice);
    else
        QCoreApplication::quit();
    return NSTerminateCancel;
}
@end

// The menu's target: each item reports its tag (the choice's number in menubar.rs) to Rust. It
// also watches the item's `visible`, which macOS sets to NO when the person drags the item out
// of the menu bar with the Command key.
@interface HyperboxMenuBarTarget : NSObject
- (void)choose:(NSMenuItem *)item;
@end

@implementation HyperboxMenuBarTarget
- (void)choose:(NSMenuItem *)item
{
    if (onAction)
        (*onAction)(static_cast<std::uint8_t>(item.tag));
}

- (void)observeValueForKeyPath:(NSString *)keyPath ofObject:(id)object change:(NSDictionary *)change
                       context:(void *)context
{
    if (!settingVisible && ![change[NSKeyValueChangeNewKey] boolValue] && onAction)
        (*onAction)(removedChoice);
}
@end

namespace {
NSStatusItem *statusItem = nil;
NSMenuItem *stateItem = nil;
HyperboxMenuBarTarget *target = nil;
HyperboxTerminateDelegate *terminateDelegate = nil;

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

void hyperbox_app_menubar_start(const QString &name, const QString &title, const QString &openTitle,
                                const QString &composeTitle, const QString &quitTitle,
                                rust::Fn<void(std::uint8_t)> action)
{
    if (statusItem)
        return;
    onAction = action;
    target = [HyperboxMenuBarTarget new];
    statusItem = [[NSStatusBar systemStatusBar] statusItemWithLength:NSSquareStatusItemLength];
    // macOS keeps the item's place and visibility under this name; without one, every Qt app's
    // first item is `Item-0`, and a dev build and the release app share it.
    statusItem.autosaveName = name.toNSString();
    statusItem.behavior = NSStatusItemBehaviorRemovalAllowed;
    [statusItem addObserver:target forKeyPath:@"visible" options:NSKeyValueObservingOptionNew context:nullptr];
    statusItem.button.toolTip = title.toNSString();
    NSMenu *menu = [NSMenu new];
    // The inbox state heads the menu: a section header where macOS has them (14 and later).
    if (@available(macOS 14.0, *))
        stateItem = [NSMenuItem sectionHeaderWithTitle:@""];
    else
        stateItem = [[NSMenuItem alloc] initWithTitle:@"" action:nil keyEquivalent:@""];
    stateItem.enabled = NO;
    [menu addItem:stateItem];
    [menu addItem:menuItem(openTitle, openChoice, @"")];
    [menu addItem:menuItem(composeTitle, composeChoice, @"n")];
    [menu addItem:[NSMenuItem separatorItem]];
    [menu addItem:menuItem(quitTitle, quitChoice, @"q")];
    menu.autoenablesItems = NO;
    statusItem.menu = menu;
    // The Dock menu offers New Message too, so it stays one click away when the person hides the
    // menu bar item (Apple's guidelines: do not rely on a menu bar extra alone). Qt's application
    // delegate answers applicationDockMenu: with this menu.
    NSMenu *dock = [NSMenu new];
    dock.autoenablesItems = NO;
    [dock addItem:menuItem(composeTitle, composeChoice, @"")];
    id delegate = NSApp.delegate;
    if ([delegate respondsToSelector:@selector(setDockMenu:)])
        [(id<HyperboxQtDelegate>)delegate setDockMenu:dock];
    else
        qWarning("no Dock menu: Qt's application delegate has no setDockMenu:");
    // The Dock menu's own Quit (and every other quit from the system) ends the app through
    // Hyperbox's quit flow.
    terminateDelegate = [HyperboxTerminateDelegate new];
    if ([delegate respondsToSelector:@selector(setReflectionDelegate:)])
        [(id<HyperboxQtDelegate>)delegate setReflectionDelegate:terminateDelegate];
    else
        qWarning("a quit from the Dock only hides the window: Qt's application delegate has no setReflectionDelegate:");
}

void hyperbox_app_menubar_set_visible(bool visible)
{
    if (!statusItem)
        return;
    settingVisible = true;
    statusItem.visible = visible;
    settingVisible = false;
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
