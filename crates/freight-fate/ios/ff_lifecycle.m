// The app's sound session and its time in the background.
//
// The rules for leaving and coming back live in Rust
// (`ff_core::app_lifecycle`, applied in `src/app/lifecycle.rs`). SDL already
// reports the four app notifications (resign active, background, foreground,
// become active); this file adds what SDL does not see and the two things
// only UIKit can do:
//
// - The sound session's category is Playback, set before the audio engine
//   opens its device, so the game plays with the ring/silent switch on
//   silent. cpal 0.18 sets no category (iOS's default, SoloAmbient, follows
//   the switch) but does stop and resume its own stream on an interruption.
//   With the Other apps' audio setting on (the default) the category mixes
//   with others, so music or a podcast from another app keeps playing under
//   the game; off, starting the game stops it. The setting can change while
//   the game runs (`ff_lifecycle_set_mix`).
// - Interruptions hold the game's output from the notification itself.
//   CallKit also watches for calls that don't interrupt a mixing session.
//   Interruptions and lost outputs are queued for the game loop as event
//   codes, in the order of `AppEvent::ALL`.
// - Entering the background asks iOS for extra time, which the game ends
//   once its background save is written (`ff_lifecycle_background_saved`).
// - Whether the app has been active on screen yet (`ff_lifecycle_seen`):
//   iOS can start the app before the player opens it (prewarming) and
//   suspend it out of view. The sound device waits for it, since iOS refuses
//   sound to an app out of view, and so does the problem reports run. The
//   first activation is also queued, because SDL starts listening only at
//   its first event pump and can miss it.
// - The app being ended from the foreground marks the problem reports run as
//   ended, synchronously, because nothing runs after that notification.

#import <AVFoundation/AVFoundation.h>
#import <CallKit/CallKit.h>
#import <UIKit/UIKit.h>
#import <os/lock.h>
#import <stdatomic.h>

// Codes, matching `AppEvent::ALL`'s order.
enum {
    FF_DID_BECOME_ACTIVE = 3,
    FF_OUTPUT_DEVICE_LOST = 6,
};

// Codes for the Rust sound hold, separate from the game-loop events.
enum {
    FF_SOUND_SESSION_BEGAN,
    FF_SOUND_SESSION_ENDED,
    FF_SOUND_CALL_BEGAN,
    FF_SOUND_CALL_ENDED,
    FF_SOUND_BECAME_ACTIVE,
};

static int32_t (*ff_sound_event)(int32_t);
static int32_t (*ff_sound_held)(void);

// ff_touch.m; the sound notifications and CallKit delegate run on main.
void ff_touch_update_sound_hold(int32_t held);

#define FF_LIFECYCLE_CAPACITY 32

static int32_t ff_lifecycle_queue[FF_LIFECYCLE_CAPACITY];
static unsigned ff_lifecycle_head = 0;
static unsigned ff_lifecycle_len = 0;
static os_unfair_lock ff_lifecycle_lock = OS_UNFAIR_LOCK_INIT;
// UIBackgroundTaskInvalid is an extern constant, not a compile-time one, so
// whether a task is held is its own flag.
static UIBackgroundTaskIdentifier ff_background_task;
static BOOL ff_background_task_held = NO;
static atomic_int ff_seen = 0;

static void ff_lifecycle_push(int32_t code) {
    os_unfair_lock_lock(&ff_lifecycle_lock);
    if (ff_lifecycle_len < FF_LIFECYCLE_CAPACITY) {
        unsigned tail = (ff_lifecycle_head + ff_lifecycle_len) % FF_LIFECYCLE_CAPACITY;
        ff_lifecycle_queue[tail] = code;
        ff_lifecycle_len++;
    }
    os_unfair_lock_unlock(&ff_lifecycle_lock);
}

static void ff_sound_update(int32_t event) {
    int32_t code = ff_sound_event(event);
    ff_touch_update_sound_hold(ff_sound_held());
    if (code >= 0) {
        ff_lifecycle_push(code);
    }
}

static BOOL ff_interruption_was_suspension(NSDictionary *info) {
    // This notification can arrive after iOS has already made the app active.
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
    if (@available(iOS 16.0, *)) {
        return NO;
    } else if (@available(iOS 14.5, *)) {
        NSNumber *reason = info[AVAudioSessionInterruptionReasonKey];
        return reason.unsignedIntegerValue == AVAudioSessionInterruptionReasonAppWasSuspended;
    }
    return [info[AVAudioSessionInterruptionWasSuspendedKey] boolValue];
#pragma clang diagnostic pop
}

@interface FFCallObserver : NSObject <CXCallObserverDelegate>
- (void)syncCalls:(CXCallObserver *)observer;
@end

@implementation FFCallObserver
- (void)syncCalls:(CXCallObserver *)observer {
    for (CXCall *call in observer.calls) {
        if (!call.hasEnded) {
            ff_sound_update(FF_SOUND_CALL_BEGAN);
            return;
        }
    }
    ff_sound_update(FF_SOUND_CALL_ENDED);
}

- (void)callObserver:(CXCallObserver *)observer callChanged:(__unused CXCall *)call {
    [self syncCalls:observer];
}
@end

int32_t ff_lifecycle_next(void) {
    int32_t code = -1;
    os_unfair_lock_lock(&ff_lifecycle_lock);
    if (ff_lifecycle_len > 0) {
        code = ff_lifecycle_queue[ff_lifecycle_head];
        ff_lifecycle_head = (ff_lifecycle_head + 1) % FF_LIFECYCLE_CAPACITY;
        ff_lifecycle_len--;
    }
    os_unfair_lock_unlock(&ff_lifecycle_lock);
    return code;
}

static void ff_end_background_task(void) {
    if (ff_background_task_held) {
        ff_background_task_held = NO;
        [UIApplication.sharedApplication endBackgroundTask:ff_background_task];
    }
}

void ff_lifecycle_background_saved(void) {
    if (NSThread.isMainThread) {
        ff_end_background_task();
    } else {
        dispatch_async(dispatch_get_main_queue(), ^{ ff_end_background_task(); });
    }
}

int32_t ff_lifecycle_seen(void) {
    return atomic_load(&ff_seen);
}

int32_t ff_lifecycle_wake_audio(void) {
    NSError *error = nil;
    if (![AVAudioSession.sharedInstance setActive:YES error:&error]) {
        NSLog(@"Freight Fate: the sound session would not start again: %@", error);
        return 0;
    }
    return 1;
}

// Playback, mixed with other apps' sound or not, then started.
static void ff_lifecycle_apply_category(int32_t mix) {
    AVAudioSession *session = AVAudioSession.sharedInstance;
    AVAudioSessionCategoryOptions options =
        mix ? AVAudioSessionCategoryOptionMixWithOthers : 0;
    NSError *error = nil;
    if (![session setCategory:AVAudioSessionCategoryPlayback
                  withOptions:options
                        error:&error]) {
        NSLog(@"Freight Fate: the sound session category was refused: %@", error);
    }
    if (ff_sound_held()) {
        return;
    }
    error = nil;
    if (![session setActive:YES error:&error]) {
        NSLog(@"Freight Fate: the sound session would not start: %@", error);
    }
}

void ff_lifecycle_set_mix(int32_t mix) {
    if (NSThread.isMainThread) {
        ff_lifecycle_apply_category(mix);
    } else {
        dispatch_async(dispatch_get_main_queue(), ^{ ff_lifecycle_apply_category(mix); });
    }
}

void ff_lifecycle_install(void (*terminating)(void),
                          int32_t (*sound_event)(int32_t),
                          int32_t (*sound_held)(void),
                          int32_t mix) {
    ff_sound_event = sound_event;
    ff_sound_held = sound_held;
    CXCallObserver *calls = [CXCallObserver new];
    FFCallObserver *callDelegate = [FFCallObserver new];
    [calls setDelegate:callDelegate queue:dispatch_get_main_queue()];
    [callDelegate syncCalls:calls];

    AVAudioSession *session = AVAudioSession.sharedInstance;
    ff_lifecycle_apply_category(mix);

    NSNotificationCenter *center = NSNotificationCenter.defaultCenter;
    NSOperationQueue *main = NSOperationQueue.mainQueue;
    // Read and watched in this one main-thread call, so no activation falls
    // between the two.
    if (UIApplication.sharedApplication.applicationState == UIApplicationStateActive) {
        atomic_store(&ff_seen, 1);
    }
    [center addObserverForName:UIApplicationDidBecomeActiveNotification
                        object:nil
                         queue:main
                    usingBlock:^(__unused NSNotification *note) {
                        [callDelegate syncCalls:calls];
                        ff_sound_update(FF_SOUND_BECAME_ACTIVE);
                        if (atomic_exchange(&ff_seen, 1) == 0) {
                            ff_lifecycle_push(FF_DID_BECOME_ACTIVE);
                        }
                    }];
    [center addObserverForName:AVAudioSessionInterruptionNotification
                        object:session
                         queue:main
                    usingBlock:^(NSNotification *note) {
                        NSNumber *type = note.userInfo[AVAudioSessionInterruptionTypeKey];
                        if (type == nil) {
                            return;
                        }
                        if (type.unsignedIntegerValue == AVAudioSessionInterruptionTypeBegan) {
                            if (!ff_interruption_was_suspension(note.userInfo)) {
                                ff_sound_update(FF_SOUND_SESSION_BEGAN);
                            }
                        } else if (type.unsignedIntegerValue ==
                                   AVAudioSessionInterruptionTypeEnded) {
                            ff_sound_update(FF_SOUND_SESSION_ENDED);
                        }
                    }];
    [center addObserverForName:AVAudioSessionRouteChangeNotification
                        object:session
                         queue:main
                    usingBlock:^(NSNotification *note) {
                        NSNumber *reason = note.userInfo[AVAudioSessionRouteChangeReasonKey];
                        if (reason.unsignedIntegerValue ==
                            AVAudioSessionRouteChangeReasonOldDeviceUnavailable) {
                            ff_lifecycle_push(FF_OUTPUT_DEVICE_LOST);
                        }
                    }];
    [center addObserverForName:UIApplicationDidEnterBackgroundNotification
                        object:nil
                         queue:main
                    usingBlock:^(__unused NSNotification *note) {
                        if (ff_background_task_held) {
                            return;
                        }
                        UIBackgroundTaskIdentifier task = [UIApplication.sharedApplication
                            beginBackgroundTaskWithName:@"Save the drive"
                                      expirationHandler:^{ ff_end_background_task(); }];
                        if (task != UIBackgroundTaskInvalid) {
                            ff_background_task = task;
                            ff_background_task_held = YES;
                        }
                    }];
    [center addObserverForName:UIApplicationWillTerminateNotification
                        object:nil
                         queue:nil
                    usingBlock:^(__unused NSNotification *note) { terminating(); }];
}
