#include "dock.h"

#include "menubar.h"

#include <QtCore/QCoreApplication>
#include <QtCore/QEvent>
#include <QtCore/QString>
#include <QtGui/QGuiApplication>
#include <QtGui/QWindow>

#import <AppKit/AppKit.h>

// AppKit objects here are owned under ARC only (build.rs sets -fobjc-arc).
#if !__has_feature(objc_arc)
#error "build with -fobjc-arc"
#endif

namespace {
// The badge's text, given again when the icon comes back to the Dock.
NSString *badge = nil;
// Settings › General › Show Hyperbox in › Menu bar only: in the Dock only while a window is open.
bool windowsOnly = false;

// A window the person sees as Hyperbox's (the main window, a compose window), not a popup.
bool isAppWindow(const QWindow *window)
{
    const Qt::WindowType type = window->type();
    return window->isTopLevel() && (type == Qt::Window || type == Qt::Dialog);
}

bool windowOpen()
{
    for (QWindow *window : QGuiApplication::topLevelWindows())
        if (isAppWindow(window) && window->isVisible())
            return true;
    return false;
}

// Regular puts the icon in the Dock, the app in Command Tab and its menus in the menu bar;
// Accessory takes them away. Hyperbox leaves the Dock only while its menu bar item shows, so it
// always has a way back. `showing` is a window that is about to show: the policy changes before
// the window activates, or the menu bar keeps the last app's menus.
void apply(bool showing = false)
{
    const bool inDock = !windowsOnly || !hyperbox_app_menubar_shown() || showing || windowOpen();
    const NSApplicationActivationPolicy policy =
        inDock ? NSApplicationActivationPolicyRegular : NSApplicationActivationPolicyAccessory;
    if (NSApp.activationPolicy == policy)
        return;
    [NSApp setActivationPolicy:policy];
    if (inDock)
        NSApp.dockTile.badgeLabel = badge;
}

// Follows each app window as it shows and hides. A window shows its own Show event before the
// system shows it; a hide is counted after the window is hidden, on the next turn of the loop, so
// a window that hides while another shows keeps the icon.
class WindowWatch : public QObject
{
protected:
    bool eventFilter(QObject *object, QEvent *event) override
    {
        const QEvent::Type type = event->type();
        if ((type == QEvent::Show || type == QEvent::Hide) && object->isWindowType()
            && isAppWindow(static_cast<QWindow *>(object))) {
            if (type == QEvent::Show)
                apply(true);
            else
                QMetaObject::invokeMethod(this, [] { apply(); }, Qt::QueuedConnection);
        }
        return false;
    }
};

WindowWatch *watch = nullptr;
} // namespace

void hyperbox_app_set_dock_badge(const QString &label)
{
    badge = label.isEmpty() ? nil : label.toNSString();
    [[NSApp dockTile] setBadgeLabel:badge];
}

void hyperbox_app_dock_follow_windows(bool only)
{
    windowsOnly = only;
    if (windowsOnly && !watch) {
        watch = new WindowWatch;
        watch->setParent(QCoreApplication::instance());
        QCoreApplication::instance()->installEventFilter(watch);
    }
    apply();
}

void hyperbox_app_dock_update()
{
    apply();
}

void hyperbox_app_register_with_appkit()
{
    [NSApplication sharedApplication];
    [NSApp setActivationPolicy:NSApplicationActivationPolicyAccessory];
    [NSApp finishLaunching];
}
