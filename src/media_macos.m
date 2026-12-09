// Native macOS audio & video playback via AVFoundation (zero external
// dependencies). Compiled only when targeting macOS; links only standard
// Apple system frameworks (AVFoundation, CoreMedia, CoreVideo, Foundation).

#import <AVFoundation/AVFoundation.h>
#import <CoreFoundation/CoreFoundation.h>
#import <CoreMedia/CoreMedia.h>
#import <CoreVideo/CoreVideo.h>
#import <Foundation/Foundation.h>
#include <math.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

typedef struct ShelfMacPlayer {
    AVURLAsset *asset;
    AVPlayerItem *item;
    AVPlayer *player;
    AVPlayerItemVideoOutput *video_output;
    id end_observer;
    double rate;
    double volume;
    double pending_seek;
    bool has_pending_seek;
    bool playing;
    bool video;
    _Atomic bool eos;
    char error_msg[256];
    bool has_error;
} ShelfMacPlayer;

static void write_err(char *buf, size_t len, const char *msg) {
    if (!buf || len == 0) {
        return;
    }
    if (!msg) {
        buf[0] = '\0';
        return;
    }
    strncpy(buf, msg, len - 1);
    buf[len - 1] = '\0';
}

ShelfMacPlayer *shelf_mac_player_open(
    const char *path,
    int video,
    double start,
    int play,
    char *err_buf,
    size_t err_len
) {
    @autoreleasepool {
        if (!path || path[0] == '\0') {
            write_err(err_buf, err_len, "empty media path");
            return NULL;
        }
        NSString *ns_path = [NSString stringWithUTF8String:path];
        if (!ns_path) {
            write_err(err_buf, err_len, "invalid UTF-8 path");
            return NULL;
        }
        NSURL *url = [NSURL fileURLWithPath:ns_path];
        if (!url) {
            write_err(err_buf, err_len, "cannot build file URL");
            return NULL;
        }
        NSDictionary *opts = @{AVURLAssetPreferPreciseDurationAndTimingKey: @YES};
        AVURLAsset *asset = [AVURLAsset URLAssetWithURL:url options:opts];
        AVPlayerItem *item = [AVPlayerItem playerItemWithAsset:asset];
        if (!item) {
            write_err(err_buf, err_len, "AVPlayerItem creation failed");
            return NULL;
        }
        item.audioTimePitchAlgorithm = AVAudioTimePitchAlgorithmTimeDomain;

        AVPlayerItemVideoOutput *output = nil;
        if (video != 0) {
            NSDictionary *pix_attrs = @{
                (id)kCVPixelBufferPixelFormatTypeKey: @(kCVPixelFormatType_32BGRA)
            };
            output = [[AVPlayerItemVideoOutput alloc] initWithPixelBufferAttributes:pix_attrs];
            [item addOutput:output];
        }

        AVPlayer *player = [AVPlayer playerWithPlayerItem:item];
        if (!player) {
            write_err(err_buf, err_len, "AVPlayer creation failed");
            return NULL;
        }
        player.automaticallyWaitsToMinimizeStalling = NO;
        player.actionAtItemEnd = AVPlayerActionAtItemEndPause;

        ShelfMacPlayer *p = (ShelfMacPlayer *)calloc(1, sizeof(ShelfMacPlayer));
        if (!p) {
            write_err(err_buf, err_len, "out of memory");
            return NULL;
        }
        p->asset = asset;
        p->item = item;
        p->player = player;
        p->video_output = output;
        p->rate = 1.0;
        p->volume = 1.0;
        p->playing = (play != 0);
        p->video = (video != 0);
        atomic_init(&p->eos, false);

        if (start > 0.5) {
            p->pending_seek = start;
            p->has_pending_seek = true;
            CMTime target = CMTimeMakeWithSeconds(start, 600);
            [player seekToTime:target toleranceBefore:kCMTimeZero toleranceAfter:kCMTimeZero];
        }

        ShelfMacPlayer *weak_p = p;
        p->end_observer = [[NSNotificationCenter defaultCenter]
            addObserverForName:AVPlayerItemDidPlayToEndTimeNotification
                        object:item
                         queue:nil
                    usingBlock:^(__unused NSNotification *note) {
                        atomic_store(&weak_p->eos, true);
                    }];

        if (play != 0) {
            player.rate = (float)p->rate;
        } else {
            [player pause];
        }
        return p;
    }
}

void shelf_mac_player_destroy(ShelfMacPlayer *p) {
    if (!p) {
        return;
    }
    @autoreleasepool {
        if (p->end_observer) {
            [[NSNotificationCenter defaultCenter] removeObserver:p->end_observer];
            p->end_observer = nil;
        }
        if (p->player) {
            [p->player pause];
            [p->player replaceCurrentItemWithPlayerItem:nil];
        }
        if (p->item && p->video_output) {
            [p->item removeOutput:p->video_output];
        }
        p->video_output = nil;
        p->player = nil;
        p->item = nil;
        p->asset = nil;
        free(p);
    }
}

void shelf_mac_player_update(ShelfMacPlayer *p) {
    if (!p) {
        return;
    }
    @autoreleasepool {
        CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.0, true);
        if (!p->has_error && p->item.status == AVPlayerItemStatusFailed) {
            p->has_error = true;
            const char *desc = p->item.error.localizedDescription.UTF8String;
            write_err(p->error_msg, sizeof(p->error_msg), desc ? desc : "AVFoundation playback failed");
            return;
        }
        if (!p->has_error && p->player.status == AVPlayerStatusFailed) {
            p->has_error = true;
            const char *desc = p->player.error.localizedDescription.UTF8String;
            write_err(p->error_msg, sizeof(p->error_msg), desc ? desc : "AVPlayer failed");
            return;
        }
        if (p->item.status == AVPlayerItemStatusReadyToPlay) {
            if (p->has_pending_seek) {
                CMTime target = CMTimeMakeWithSeconds(p->pending_seek, 600);
                [p->player seekToTime:target toleranceBefore:kCMTimeZero toleranceAfter:kCMTimeZero];
                p->has_pending_seek = false;
            }
            if (p->playing && !atomic_load(&p->eos)) {
                if (fabsf(p->player.rate - (float)p->rate) > 1e-3f) {
                    p->player.rate = (float)p->rate;
                }
            }
        }
    }
}

void shelf_mac_player_set_playing(ShelfMacPlayer *p, int play) {
    if (!p) {
        return;
    }
    @autoreleasepool {
        bool want = (play != 0);
        if (want && atomic_load(&p->eos)) {
            atomic_store(&p->eos, false);
            [p->player seekToTime:kCMTimeZero toleranceBefore:kCMTimeZero toleranceAfter:kCMTimeZero];
        }
        p->playing = want;
        if (want) {
            p->player.rate = (float)p->rate;
        } else {
            [p->player pause];
        }
    }
}

void shelf_mac_player_set_rate(ShelfMacPlayer *p, double rate) {
    if (!p) {
        return;
    }
    @autoreleasepool {
        if (rate < 0.25) {
            rate = 0.25;
        }
        if (rate > 4.0) {
            rate = 4.0;
        }
        p->rate = rate;
        if (p->playing && !atomic_load(&p->eos)) {
            p->player.rate = (float)rate;
        }
    }
}

void shelf_mac_player_set_volume(ShelfMacPlayer *p, double volume) {
    if (!p) {
        return;
    }
    @autoreleasepool {
        if (volume < 0.0) {
            volume = 0.0;
        }
        if (volume > 1.0) {
            volume = 1.0;
        }
        p->volume = volume;
        p->player.volume = (float)volume;
    }
}

void shelf_mac_player_seek(ShelfMacPlayer *p, double sec) {
    if (!p) {
        return;
    }
    @autoreleasepool {
        if (sec < 0.0) {
            sec = 0.0;
        }
        atomic_store(&p->eos, false);
        p->pending_seek = sec;
        if (p->item.status == AVPlayerItemStatusReadyToPlay) {
            p->has_pending_seek = false;
            CMTime target = CMTimeMakeWithSeconds(sec, 600);
            [p->player seekToTime:target toleranceBefore:kCMTimeZero toleranceAfter:kCMTimeZero];
        } else {
            p->has_pending_seek = true;
        }
    }
}

double shelf_mac_player_position(ShelfMacPlayer *p) {
    if (!p) {
        return 0.0;
    }
    @autoreleasepool {
        if (p->has_pending_seek) {
            return p->pending_seek;
        }
        CMTime cur = [p->player currentTime];
        if (CMTIME_IS_NUMERIC(cur)) {
            double s = CMTimeGetSeconds(cur);
            if (isfinite(s) && s >= 0.0) {
                return s;
            }
        }
        return 0.0;
    }
}

double shelf_mac_player_duration(ShelfMacPlayer *p) {
    if (!p) {
        return -1.0;
    }
    @autoreleasepool {
        CMTime dur = p->item.duration;
        if (!CMTIME_IS_NUMERIC(dur) && p->asset) {
            dur = p->asset.duration;
        }
        if (CMTIME_IS_NUMERIC(dur)) {
            double d = CMTimeGetSeconds(dur);
            if (isfinite(d) && d > 0.0) {
                return d;
            }
        }
        return -1.0;
    }
}

int shelf_mac_player_ended(ShelfMacPlayer *p) {
    if (!p) {
        return 0;
    }
    return atomic_load(&p->eos) ? 1 : 0;
}

int shelf_mac_player_error(ShelfMacPlayer *p, char *buf, size_t len) {
    if (!p || !p->has_error) {
        return 0;
    }
    write_err(buf, len, p->error_msg);
    return 1;
}

int shelf_mac_player_copy_frame(
    ShelfMacPlayer *p,
    int *w_out,
    int *h_out,
    uint8_t **rgba_out
) {
    if (!p || !p->video_output || !w_out || !h_out || !rgba_out) {
        return 0;
    }
    @autoreleasepool {
        CMTime t = [p->player currentTime];
        if (!CMTIME_IS_NUMERIC(t)) {
            return 0;
        }
        if (![p->video_output hasNewPixelBufferForItemTime:t]) {
            return 0;
        }
        CVPixelBufferRef pb = [p->video_output copyPixelBufferForItemTime:t itemTimeForDisplay:NULL];
        if (!pb) {
            return 0;
        }
        CVPixelBufferLockBaseAddress(pb, kCVPixelBufferLock_ReadOnly);
        size_t src_w = CVPixelBufferGetWidth(pb);
        size_t src_h = CVPixelBufferGetHeight(pb);
        size_t stride = CVPixelBufferGetBytesPerRow(pb);
        const uint8_t *src = (const uint8_t *)CVPixelBufferGetBaseAddress(pb);
        if (!src || src_w == 0 || src_h == 0 || stride < src_w * 4) {
            CVPixelBufferUnlockBaseAddress(pb, kCVPixelBufferLock_ReadOnly);
            CVPixelBufferRelease(pb);
            return 0;
        }

        // Cap desktop video frames at 1280x720 to keep texture upload fast.
        size_t dst_w = src_w;
        size_t dst_h = src_h;
        if (dst_w > 1280 || dst_h > 720) {
            double sx = 1280.0 / (double)src_w;
            double sy = 720.0 / (double)src_h;
            double s = sx < sy ? sx : sy;
            dst_w = (size_t)llround((double)src_w * s);
            dst_h = (size_t)llround((double)src_h * s);
            if (dst_w < 2) dst_w = 2;
            if (dst_h < 2) dst_h = 2;
        }

        uint8_t *dst = (uint8_t *)malloc(dst_w * dst_h * 4);
        if (!dst) {
            CVPixelBufferUnlockBaseAddress(pb, kCVPixelBufferLock_ReadOnly);
            CVPixelBufferRelease(pb);
            return 0;
        }

        if (dst_w == src_w && dst_h == src_h) {
            for (size_t y = 0; y < dst_h; y++) {
                const uint8_t *srow = src + y * stride;
                uint8_t *drow = dst + y * dst_w * 4;
                for (size_t x = 0; x < dst_w; x++) {
                    drow[x * 4 + 0] = srow[x * 4 + 2];
                    drow[x * 4 + 1] = srow[x * 4 + 1];
                    drow[x * 4 + 2] = srow[x * 4 + 0];
                    drow[x * 4 + 3] = 255;
                }
            }
        } else {
            for (size_t y = 0; y < dst_h; y++) {
                size_t sy = (y * src_h) / dst_h;
                const uint8_t *srow = src + sy * stride;
                uint8_t *drow = dst + y * dst_w * 4;
                for (size_t x = 0; x < dst_w; x++) {
                    size_t sx = (x * src_w) / dst_w;
                    drow[x * 4 + 0] = srow[sx * 4 + 2];
                    drow[x * 4 + 1] = srow[sx * 4 + 1];
                    drow[x * 4 + 2] = srow[sx * 4 + 0];
                    drow[x * 4 + 3] = 255;
                }
            }
        }

        CVPixelBufferUnlockBaseAddress(pb, kCVPixelBufferLock_ReadOnly);
        CVPixelBufferRelease(pb);
        *w_out = (int)dst_w;
        *h_out = (int)dst_h;
        *rgba_out = dst;
        return 1;
    }
}

void shelf_mac_free_buf(uint8_t *buf) {
    free(buf);
}
