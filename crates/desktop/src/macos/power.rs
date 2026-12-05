//! Low Power Mode (`NSProcessInfo.isLowPowerModeEnabled`) stands in for the Linux power-saver
//! profile: the background calendar sync and attachment prefetch wait while it is on.

use block2::RcBlock;
use objc2_foundation::{
    NSNotificationCenter, NSOperationQueue, NSProcessInfo,
    NSProcessInfoPowerStateDidChangeNotification,
};

/// Reports Low Power Mode now and at each change. The observer stays for the life of the process.
pub async fn watch_power_saver(changed: impl Fn(bool) + Send + Sync + 'static) {
    changed(NSProcessInfo::processInfo().isLowPowerModeEnabled());
    let block = RcBlock::new(move |_notification| {
        changed(NSProcessInfo::processInfo().isLowPowerModeEnabled());
    });
    // SAFETY: the block captures a `Send + Sync` closure, and the main queue runs it on the
    // main thread, where Qt's event loop runs the run loop.
    let observer = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(NSProcessInfoPowerStateDidChangeNotification),
            None,
            Some(&NSOperationQueue::mainQueue()),
            &block,
        )
    };
    std::mem::forget(observer);
}
