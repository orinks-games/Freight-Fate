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
// - An interruption (a call, an alarm, Siri) and a lost output (headphones
//   out, a Bluetooth device gone) are queued for the game loop as event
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
#import <UIKit/UIKit.h>
#import <os/lock.h>
#import <stdatomic.h>

// Codes, matching `AppEvent::ALL`'s order.
enum {
    FF_DID_BECOME_ACTIVE = 3,
    FF_AUDIO_INTERRUPTION_BEGAN = 4,
    FF_AUDIO_INTERRUPTION_ENDED = 5,
    FF_OUTPUT_DEVICE_LOST = 6,
};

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

void ff_lifecycle_install(void (*terminating)(void), int32_t mix) {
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
                        if (atomic_exchange(&ff_seen, 1) == 0) {
                            ff_lifecycle_push(FF_DID_BECOME_ACTIVE);
                        }
                    }];
    [center addObserverForName:AVAudioSessionInterruptionNotification
                        object:session
                         queue:main
                    usingBlock:^(NSNotification *note) {
                        NSNumber *type = note.userInfo[AVAudioSessionInterruptionTypeKey];
                        if (type.unsignedIntegerValue == AVAudioSessionInterruptionTypeBegan) {
                            ff_lifecycle_push(FF_AUDIO_INTERRUPTION_BEGAN);
                        } else {
                            ff_lifecycle_push(FF_AUDIO_INTERRUPTION_ENDED);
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
