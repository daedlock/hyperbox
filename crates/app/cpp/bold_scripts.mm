#include "bold_scripts.h"

#include <QtCore/QDirIterator>
#include <QtCore/QString>
#include <QtGui/QFontDatabase>
#include <QtGui/QGuiApplication>
#include <QtGui/private/qguiapplication_p.h>
#include <QtGui/qpa/qplatformfontdatabase.h>
#include <QtGui/qpa/qplatformintegration.h>
#include <utility>

#import <CoreText/CoreText.h>
#import <Foundation/Foundation.h>

// The Core Text objects here are owned under ARC only (build.rs sets -fobjc-arc).
#if !__has_feature(objc_arc)
#error "build with -fobjc-arc"
#endif

namespace {

// The fonts that macOS puts in place of its own font at `weight`, one or more for each script.
NSArray *standIns(double weight)
{
    const id system = CFBridgingRelease(CTFontCreateUIFontForLanguage(kCTFontUIFontSystem, 0, nullptr));
    if (!system) return nil;
    NSDictionary *traits = @{ (id)kCTFontTraitsAttribute : @{ (id)kCTFontWeightTrait : @(weight) } };
    const id bolder = CFBridgingRelease(CTFontDescriptorCreateWithAttributes((__bridge CFDictionaryRef)traits));
    const id font = CFBridgingRelease(CTFontCreateCopyWithAttributes(
        (__bridge CTFontRef)system, 0, nullptr, (__bridge CTFontDescriptorRef)bolder));
    if (!font) return nil;
    const id languages = CFBridgingRelease(CFLocaleCopyPreferredLanguages());
    return CFBridgingRelease(
        CTFontCopyDefaultCascadeListForLanguages((__bridge CTFontRef)font, (__bridge CFArrayRef)languages));
}

id attribute(id font, CFStringRef name)
{
    return CFBridgingRelease(CTFontDescriptorCopyAttribute((__bridge CTFontDescriptorRef)font, name));
}

// Qt 6.12 registers only the regular cut of these fonts (QCoreTextFontDatabase::fallbacksForFamily)
// and draws every weight with it. The caller holds Qt's font lock.
void registerCuts()
{
    // Qt adds the regular cuts here. They come first: Qt adds nothing to a family that it knows.
    QGuiApplicationPrivate::platformIntegration()->fontDatabase()->fallbacksForFamily(
        QString(), QFont::StyleNormal, QFont::AnyStyle, QFontDatabasePrivate::ExtendedScript(QChar::Script_Common));
    // The weights of the interface and of bold mail, as Core Text and as Qt write them.
    constexpr std::pair<double, QFont::Weight> weights[] = {
        { 0.23, QFont::Medium }, { 0.3, QFont::DemiBold }, { 0.4, QFont::Bold }
    };
    for (const auto &[weight, qtWeight] : weights) {
        for (id font in standIns(weight)) {
            NSString *family = attribute(font, kCTFontFamilyNameAttribute);
            NSString *style = attribute(font, kCTFontStyleNameAttribute);
            NSDictionary *traits = attribute(font, kCTFontTraitsAttribute);
            // Qt finds every cut of a font with a public name. One without a bolder cut (the emoji)
            // comes back as its regular one.
            if (![family hasPrefix:@"."] || [traits[(id)kCTFontWeightTrait] doubleValue] <= 0) continue;
            // Qt owns the handle and releases it.
            void *handle = const_cast<void *>(CFBridgingRetain(font));
            QPlatformFontDatabase::registerFont(QString::fromNSString(family), QString::fromNSString(style),
                                                QStringLiteral("CoreText"), qtWeight, QFont::StyleNormal,
                                                QFont::Unstretched, true, true, 0, false, false,
                                                QSupportedWritingSystems(), handle);
        }
    }
}

// Mail pages read Qt's fonts on their layout thread, and the lock that guards them is private to Qt.
// addApplicationFont emits fontDatabaseChanged with the lock held, so the cuts go in from there. When
// the fonts of the system change, Qt empties its list and emits the signal without the lock: then a
// font of the app is added once more.
void fontsChanged()
{
    static bool locked = false;
    if (locked) {
        @autoreleasepool { registerCuts(); }
        return;
    }
    QDirIterator fonts(QStringLiteral(":/"), { QStringLiteral("*.ttf") }, QDir::Files, QDirIterator::Subdirectories);
    locked = true;
    QFontDatabase::addApplicationFont(fonts.next());
    locked = false;
}

} // namespace

void hyperbox_app_add_bold_scripts()
{
    const auto changes = QObject::connect(qGuiApp, &QGuiApplication::fontDatabaseChanged, qGuiApp, fontsChanged);
    // Qt removes the fonts of the app when the app ends, and nothing is drawn after that.
    QObject::connect(qGuiApp, &QCoreApplication::aboutToQuit, qGuiApp, [changes] { QObject::disconnect(changes); });
    fontsChanged();
}
