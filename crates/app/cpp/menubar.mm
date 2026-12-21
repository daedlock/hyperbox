#include "menubar.h"
#include "dock.h"

#include <optional>

#include <QtCore/QCoreApplication>
#include <QtCore/QDebug>
#include <QtCore/QEvent>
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

// A quit from the system. `tell application … to quit`, the Dock menu's Quit and a logout send
// the quit Apple event; AppKit's own handler would call terminate:, and Qt's delegate would then
// send Qt's Quit event, which the main window refuses while Hyperbox runs in the background (the
// menu bar item): the window hid and the app stayed. Hyperbox takes the event itself: it suspends
// the event, runs its own quit flow as the Quit choice (the question about unsent mail, the
// drafts, then the end), and resumes the event with the answer: yes when the process ends
// (hyperbox_app_answer_quit, after Qt's event loop and the app's last steps), no when the person
// keeps working (hyperbox_app_cancel_quit). AppleScript and a logout then get a clean answer, not
// "User canceled (-128)". Not NSTerminateLater: AppKit then runs a modal loop inside terminate:
// until replyToApplicationShouldTerminate:, which Qt's event loop cannot leave, and the app
// never ended (2026-12-06).
@interface HyperboxQuitEvents : NSObject
- (void)handleQuit:(NSAppleEventDescriptor *)event withReplyEvent:(NSAppleEventDescriptor *)reply;
@end

namespace {
// The quit Apple event that waits for the flow's answer.
NSAppleEventManagerSuspensionID suspendedQuit = nullptr;

void answerQuit(bool yes)
{
    if (!suspendedQuit)
        return;
    NSAppleEventManager *events = [NSAppleEventManager sharedAppleEventManager];
    if (!yes) {
        NSAppleEventDescriptor *reply = [events replyAppleEventForSuspensionID:suspendedQuit];
        [reply setParamDescriptor:[NSAppleEventDescriptor descriptorWithInt32:userCanceledErr]
                       forKeyword:keyErrorNumber];
    }
    [events resumeWithSuspensionID:suspendedQuit];
    suspendedQuit = nullptr;
}
} // namespace

@implementation HyperboxQuitEvents
- (void)handleQuit:(NSAppleEventDescriptor *)event withReplyEvent:(NSAppleEventDescriptor *)reply
{
    if (!onAction) {
        hyperbox_app_quit();
        return;
    }
    // The choice runs the flow; a second request while the first waits (the Dock's Quit twice)
    // brings the question to the front again and is answered at once.
    (*onAction)(quitChoice);
    if (!suspendedQuit)
        suspendedQuit = [[NSAppleEventManager sharedAppleEventManager] suspendCurrentAppleEvent];
}
@end

// AppKit's terminate: with no Apple event: a host's Qt.quit() (QCocoaIntegration::quit goes
// through terminate:). Qt's delegate forwards it here; the request is the Quit choice, so the
// flow ends the app while it runs in the background, and the answer is Qt's: cancel, and the
// app ends by itself. The flow's end never comes back here (hyperbox_app_quit sends Qt's Quit
// event itself): before, the flow ended with Qt.quit(), which AppKit brought back as a new
// request, and the app never ended when no window was on show to end it (a start at login).
@interface HyperboxTerminateDelegate : NSObject <NSApplicationDelegate>
@end

@implementation HyperboxTerminateDelegate
- (NSApplicationTerminateReply)applicationShouldTerminate:(NSApplication *)sender
{
    if (onAction)
        (*onAction)(quitChoice);
    else
        hyperbox_app_quit();
    return NSTerminateCancel;
}
@end

// Queued, as Qt.quit() is (quit.cpp): the quit runs after the handler that asked for it returns.
void hyperbox_app_quit()
{
    QMetaObject::invokeMethod(QCoreApplication::instance(), [] {
        QEvent quit(QEvent::Quit);
        QCoreApplication::sendEvent(QCoreApplication::instance(), &quit);
    }, Qt::QueuedConnection);
}

void hyperbox_app_cancel_quit()
{
    answerQuit(false);
}

void hyperbox_app_answer_quit()
{
    answerQuit(true);
}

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
    hyperbox_app_dock_update();
}
@end

namespace {
NSStatusItem *statusItem = nil;
NSMenuItem *stateItem = nil;
HyperboxMenuBarTarget *target = nil;
HyperboxTerminateDelegate *terminateDelegate = nil;
HyperboxQuitEvents *quitEvents = nil;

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
    // Every quit from the system (the Dock menu's Quit, AppleScript, a logout) and a host's
    // Qt.quit() end the app through Hyperbox's quit flow.
    quitEvents = [HyperboxQuitEvents new];
    [[NSAppleEventManager sharedAppleEventManager] setEventHandler:quitEvents
                                                      andSelector:@selector(handleQuit:withReplyEvent:)
                                                    forEventClass:kCoreEventClass
                                                       andEventID:kAEQuitApplication];
    terminateDelegate = [HyperboxTerminateDelegate new];
    if ([delegate respondsToSelector:@selector(setReflectionDelegate:)])
        [(id<HyperboxQtDelegate>)delegate setReflectionDelegate:terminateDelegate];
    else
        qWarning("a Qt.quit() only hides the window: Qt's application delegate has no setReflectionDelegate:");
    hyperbox_app_dock_update();
}

void hyperbox_app_menubar_set_visible(bool visible)
{
    if (!statusItem)
        return;
    settingVisible = true;
    statusItem.visible = visible;
    settingVisible = false;
    hyperbox_app_dock_update();
}

bool hyperbox_app_menubar_shown()
{
    return statusItem && statusItem.visible;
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
