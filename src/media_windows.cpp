// Native Windows audio & video playback via Windows Media Foundation
// (IMFMediaEngine + IWICBitmap software TransferVideoFrame), with zero
// external dependencies. Compiled only when targeting Windows with static CRT.

#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <dxgiformat.h>
#include <mfapi.h>
#include <mfidl.h>
#include <mfmediaengine.h>
#include <objbase.h>
#include <oleauto.h>
#include <shlwapi.h>
#include <wincodec.h>

#include <atomic>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <mutex>
#include <string>

namespace {

std::once_flag g_mf_once;
bool g_mf_ready = false;

bool ensure_com_and_mf() {
    HRESULT co = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    (void)co; // RPC_E_CHANGED_MODE (STA already initialized by windowing) is fine.
    std::call_once(g_mf_once, []() {
        HRESULT hr = MFStartup(MF_VERSION, MFSTARTUP_LITE);
        g_mf_ready = SUCCEEDED(hr);
    });
    return g_mf_ready;
}

void write_err(char *buf, size_t len, const char *msg) {
    if (!buf || len == 0) {
        return;
    }
    if (!msg) {
        buf[0] = '\0';
        return;
    }
    std::strncpy(buf, msg, len - 1);
    buf[len - 1] = '\0';
}

std::wstring utf8_to_wide(const char *s) {
    if (!s || s[0] == '\0') {
        return {};
    }
    int needed = MultiByteToWideChar(CP_UTF8, 0, s, -1, nullptr, 0);
    if (needed <= 1) {
        return {};
    }
    std::wstring out(static_cast<size_t>(needed - 1), L'\0');
    MultiByteToWideChar(CP_UTF8, 0, s, -1, &out[0], needed);
    return out;
}

std::wstring strip_verbatim_prefix(std::wstring path) {
    if (path.rfind(L"\\\\?\\UNC\\", 0) == 0) {
        return L"\\\\" + path.substr(8);
    }
    if (path.rfind(L"\\\\?\\", 0) == 0) {
        return path.substr(4);
    }
    return path;
}

std::wstring path_to_file_url(const std::wstring &raw_path) {
    std::wstring path = strip_verbatim_prefix(raw_path);
    DWORD url_len = 2048;
    std::wstring url(url_len, L'\0');
    HRESULT hr = UrlCreateFromPathW(path.c_str(), &url[0], &url_len, 0);
    if (hr == E_POINTER) {
        url.resize(url_len + 1, L'\0');
        hr = UrlCreateFromPathW(path.c_str(), &url[0], &url_len, 0);
    }
    if (SUCCEEDED(hr)) {
        url.resize(url_len);
        return url;
    }
    return path;
}

class EngineNotify final : public IMFMediaEngineNotify {
public:
    EngineNotify() = default;

    std::atomic<bool> ready{false};
    std::atomic<bool> ended{false};
    std::atomic<bool> has_error{false};
    std::mutex err_mu;
    std::string err_text;

    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID riid, void **ppv) override {
        if (!ppv) {
            return E_POINTER;
        }
        if (riid == IID_IUnknown || riid == IID_IMFMediaEngineNotify) {
            *ppv = static_cast<IMFMediaEngineNotify *>(this);
            AddRef();
            return S_OK;
        }
        *ppv = nullptr;
        return E_NOINTERFACE;
    }

    ULONG STDMETHODCALLTYPE AddRef() override {
        return static_cast<ULONG>(ref_count_.fetch_add(1, std::memory_order_relaxed) + 1);
    }

    ULONG STDMETHODCALLTYPE Release() override {
        ULONG n = static_cast<ULONG>(ref_count_.fetch_sub(1, std::memory_order_acq_rel) - 1);
        if (n == 0) {
            delete this;
        }
        return n;
    }

    HRESULT STDMETHODCALLTYPE EventNotify(DWORD event, DWORD_PTR param1, DWORD param2) override {
        switch (event) {
            case MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA:
            case MF_MEDIA_ENGINE_EVENT_CANPLAY:
            case MF_MEDIA_ENGINE_EVENT_CANPLAYTHROUGH:
                ready.store(true, std::memory_order_release);
                break;
            case MF_MEDIA_ENGINE_EVENT_ENDED:
                ended.store(true, std::memory_order_release);
                break;
            case MF_MEDIA_ENGINE_EVENT_ERROR: {
                char msg[128];
                std::snprintf(
                    msg,
                    sizeof(msg),
                    "Media Foundation error %u (0x%08lx)",
                    static_cast<unsigned>(param1),
                    static_cast<unsigned long>(param2)
                );
                {
                    std::lock_guard<std::mutex> lock(err_mu);
                    err_text = msg;
                }
                has_error.store(true, std::memory_order_release);
                break;
            }
            default:
                break;
        }
        return S_OK;
    }

private:
    std::atomic<long> ref_count_{1};
};

} // namespace

struct ShelfWinPlayer {
    IMFMediaEngine *engine = nullptr;
    EngineNotify *notify = nullptr;
    IWICImagingFactory *wic = nullptr;
    IWICBitmap *bitmap = nullptr;
    UINT bitmap_w = 0;
    UINT bitmap_h = 0;
    double rate = 1.0;
    double volume = 1.0;
    double pending_seek = 0.0;
    bool has_pending_seek = false;
    bool playing = false;
    bool video = false;
    bool started_play = false;
};

extern "C" {

int shelf_win_media_available(void) {
    if (!ensure_com_and_mf()) {
        return 0;
    }
    IMFMediaEngineClassFactory *factory = nullptr;
    HRESULT hr = CoCreateInstance(
        CLSID_MFMediaEngineClassFactory,
        nullptr,
        CLSCTX_INPROC_SERVER,
        IID_IMFMediaEngineClassFactory,
        reinterpret_cast<void **>(&factory)
    );
    if (SUCCEEDED(hr) && factory) {
        factory->Release();
        return 1;
    }
    return 0;
}

ShelfWinPlayer *shelf_win_player_open(
    const char *path,
    int video,
    double start,
    int play,
    char *err_buf,
    size_t err_len
) {
    if (!path || path[0] == '\0') {
        write_err(err_buf, err_len, "empty media path");
        return nullptr;
    }
    if (!ensure_com_and_mf()) {
        write_err(err_buf, err_len, "MFStartup failed");
        return nullptr;
    }

    IMFMediaEngineClassFactory *factory = nullptr;
    HRESULT hr = CoCreateInstance(
        CLSID_MFMediaEngineClassFactory,
        nullptr,
        CLSCTX_INPROC_SERVER,
        IID_IMFMediaEngineClassFactory,
        reinterpret_cast<void **>(&factory)
    );
    if (FAILED(hr) || !factory) {
        write_err(err_buf, err_len, "cannot create Media Foundation engine factory");
        return nullptr;
    }

    IMFAttributes *attrs = nullptr;
    hr = MFCreateAttributes(&attrs, 4);
    if (FAILED(hr) || !attrs) {
        factory->Release();
        write_err(err_buf, err_len, "MFCreateAttributes failed");
        return nullptr;
    }

    EngineNotify *notify = new EngineNotify();
    attrs->SetUnknown(MF_MEDIA_ENGINE_CALLBACK, notify);
    if (video != 0) {
        attrs->SetUINT32(MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM);
    }

    DWORD flags = video != 0 ? 0 : MF_MEDIA_ENGINE_AUDIOONLY;
    IMFMediaEngine *engine = nullptr;
    hr = factory->CreateInstance(flags, attrs, &engine);
    attrs->Release();
    factory->Release();
    if (FAILED(hr) || !engine) {
        notify->Release();
        write_err(err_buf, err_len, "IMFMediaEngine CreateInstance failed");
        return nullptr;
    }

    std::wstring wpath = utf8_to_wide(path);
    std::wstring url = path_to_file_url(wpath);
    BSTR bstr = SysAllocString(url.c_str());
    if (!bstr) {
        engine->Shutdown();
        engine->Release();
        notify->Release();
        write_err(err_buf, err_len, "out of memory");
        return nullptr;
    }

    engine->SetAutoPlay(play != 0 ? TRUE : FALSE);
    hr = engine->SetSource(bstr);
    SysFreeString(bstr);
    if (FAILED(hr)) {
        engine->Shutdown();
        engine->Release();
        notify->Release();
        write_err(err_buf, err_len, "IMFMediaEngine SetSource failed");
        return nullptr;
    }

    auto *p = new ShelfWinPlayer();
    p->engine = engine;
    p->notify = notify;
    p->rate = 1.0;
    p->volume = 1.0;
    p->playing = (play != 0);
    p->video = (video != 0);
    if (start > 0.5) {
        p->pending_seek = start;
        p->has_pending_seek = true;
    }
    if (play != 0) {
        engine->Play();
    } else {
        engine->Pause();
    }
    return p;
}

void shelf_win_player_destroy(ShelfWinPlayer *p) {
    if (!p) {
        return;
    }
    if (p->engine) {
        p->engine->Shutdown();
        p->engine->Release();
        p->engine = nullptr;
    }
    if (p->bitmap) {
        p->bitmap->Release();
        p->bitmap = nullptr;
    }
    if (p->wic) {
        p->wic->Release();
        p->wic = nullptr;
    }
    if (p->notify) {
        p->notify->Release();
        p->notify = nullptr;
    }
    delete p;
}

void shelf_win_player_update(ShelfWinPlayer *p) {
    if (!p || !p->engine || !p->notify) {
        return;
    }
    if (p->notify->ready.load(std::memory_order_acquire)) {
        if (p->has_pending_seek) {
            p->engine->SetCurrentTime(p->pending_seek);
            p->has_pending_seek = false;
        }
        if (p->playing && !p->started_play && !p->notify->ended.load(std::memory_order_acquire)) {
            p->engine->SetDefaultPlaybackRate(p->rate);
            p->engine->SetPlaybackRate(p->rate);
            p->engine->Play();
            p->started_play = true;
        }
    }
}

void shelf_win_player_set_playing(ShelfWinPlayer *p, int play) {
    if (!p || !p->engine || !p->notify) {
        return;
    }
    bool want = (play != 0);
    if (want && (p->notify->ended.load(std::memory_order_acquire) || p->engine->IsEnded())) {
        p->notify->ended.store(false, std::memory_order_release);
        p->engine->SetCurrentTime(0.0);
    }
    p->playing = want;
    if (want) {
        p->engine->SetDefaultPlaybackRate(p->rate);
        p->engine->SetPlaybackRate(p->rate);
        p->engine->Play();
        p->started_play = true;
    } else {
        p->engine->Pause();
    }
}

void shelf_win_player_set_rate(ShelfWinPlayer *p, double rate) {
    if (!p || !p->engine) {
        return;
    }
    if (rate < 0.25) rate = 0.25;
    if (rate > 4.0) rate = 4.0;
    p->rate = rate;
    p->engine->SetDefaultPlaybackRate(rate);
    if (p->playing) {
        p->engine->SetPlaybackRate(rate);
    }
}

void shelf_win_player_set_volume(ShelfWinPlayer *p, double volume) {
    if (!p || !p->engine) {
        return;
    }
    if (volume < 0.0) volume = 0.0;
    if (volume > 1.0) volume = 1.0;
    p->volume = volume;
    p->engine->SetVolume(volume);
}

void shelf_win_player_seek(ShelfWinPlayer *p, double sec) {
    if (!p || !p->engine || !p->notify) {
        return;
    }
    if (sec < 0.0) sec = 0.0;
    p->notify->ended.store(false, std::memory_order_release);
    p->pending_seek = sec;
    if (p->notify->ready.load(std::memory_order_acquire)) {
        p->has_pending_seek = false;
        p->engine->SetCurrentTime(sec);
    } else {
        p->has_pending_seek = true;
    }
}

double shelf_win_player_position(ShelfWinPlayer *p) {
    if (!p || !p->engine) {
        return 0.0;
    }
    if (p->has_pending_seek) {
        return p->pending_seek;
    }
    double pos = p->engine->GetCurrentTime();
    return (std::isfinite(pos) && pos >= 0.0) ? pos : 0.0;
}

double shelf_win_player_duration(ShelfWinPlayer *p) {
    if (!p || !p->engine) {
        return -1.0;
    }
    double dur = p->engine->GetDuration();
    return (std::isfinite(dur) && dur > 0.0) ? dur : -1.0;
}

int shelf_win_player_ended(ShelfWinPlayer *p) {
    if (!p || !p->engine || !p->notify) {
        return 0;
    }
    if (p->notify->ended.load(std::memory_order_acquire)) {
        return 1;
    }
    return p->engine->IsEnded() ? 1 : 0;
}

int shelf_win_player_error(ShelfWinPlayer *p, char *buf, size_t len) {
    if (!p || !p->notify || !p->notify->has_error.load(std::memory_order_acquire)) {
        return 0;
    }
    std::lock_guard<std::mutex> lock(p->notify->err_mu);
    write_err(buf, len, p->notify->err_text.c_str());
    return 1;
}

int shelf_win_player_copy_frame(
    ShelfWinPlayer *p,
    int *w_out,
    int *h_out,
    uint8_t **rgba_out
) {
    if (!p || !p->engine || !p->video || !w_out || !h_out || !rgba_out) {
        return 0;
    }
    LONGLONG pts = 0;
    if (p->engine->OnVideoStreamTick(&pts) != S_OK) {
        return 0;
    }
    DWORD nw = 0;
    DWORD nh = 0;
    if (FAILED(p->engine->GetNativeVideoSize(&nw, &nh)) || nw == 0 || nh == 0) {
        return 0;
    }

    UINT dst_w = static_cast<UINT>(nw);
    UINT dst_h = static_cast<UINT>(nh);
    if (dst_w > 1280 || dst_h > 720) {
        double sx = 1280.0 / static_cast<double>(nw);
        double sy = 720.0 / static_cast<double>(nh);
        double s = sx < sy ? sx : sy;
        dst_w = static_cast<UINT>(std::llround(static_cast<double>(nw) * s));
        dst_h = static_cast<UINT>(std::llround(static_cast<double>(nh) * s));
        if (dst_w < 2) dst_w = 2;
        if (dst_h < 2) dst_h = 2;
    }

    if (!p->wic) {
        HRESULT hr = CoCreateInstance(
            CLSID_WICImagingFactory,
            nullptr,
            CLSCTX_INPROC_SERVER,
            IID_IWICImagingFactory,
            reinterpret_cast<void **>(&p->wic)
        );
        if (FAILED(hr) || !p->wic) {
            return 0;
        }
    }
    if (!p->bitmap || p->bitmap_w != dst_w || p->bitmap_h != dst_h) {
        if (p->bitmap) {
            p->bitmap->Release();
            p->bitmap = nullptr;
        }
        HRESULT hr = p->wic->CreateBitmap(
            dst_w,
            dst_h,
            GUID_WICPixelFormat32bppBGRA,
            WICBitmapCacheOnLoad,
            &p->bitmap
        );
        if (FAILED(hr) || !p->bitmap) {
            return 0;
        }
        p->bitmap_w = dst_w;
        p->bitmap_h = dst_h;
    }

    MFVideoNormalizedRect src_rect = {0.0f, 0.0f, 1.0f, 1.0f};
    RECT dst_rect = {0, 0, static_cast<LONG>(dst_w), static_cast<LONG>(dst_h)};
    MFARGB border = {0, 0, 0, 255};
    if (FAILED(p->engine->TransferVideoFrame(p->bitmap, &src_rect, &dst_rect, &border))) {
        return 0;
    }

    WICRect lock_rect = {0, 0, static_cast<INT>(dst_w), static_cast<INT>(dst_h)};
    IWICBitmapLock *lock = nullptr;
    if (FAILED(p->bitmap->Lock(&lock_rect, WICBitmapLockRead, &lock)) || !lock) {
        return 0;
    }

    UINT stride = 0;
    UINT buf_size = 0;
    BYTE *src = nullptr;
    HRESULT hr = lock->GetStride(&stride);
    if (SUCCEEDED(hr)) {
        hr = lock->GetDataPointer(&buf_size, &src);
    }
    if (FAILED(hr) || !src || stride < dst_w * 4 || buf_size < stride * dst_h) {
        lock->Release();
        return 0;
    }

    auto *dst = static_cast<uint8_t *>(std::malloc(static_cast<size_t>(dst_w) * dst_h * 4));
    if (!dst) {
        lock->Release();
        return 0;
    }

    for (UINT y = 0; y < dst_h; y++) {
        const uint8_t *srow = src + static_cast<size_t>(y) * stride;
        uint8_t *drow = dst + static_cast<size_t>(y) * dst_w * 4;
        for (UINT x = 0; x < dst_w; x++) {
            drow[x * 4 + 0] = srow[x * 4 + 2];
            drow[x * 4 + 1] = srow[x * 4 + 1];
            drow[x * 4 + 2] = srow[x * 4 + 0];
            drow[x * 4 + 3] = 255;
        }
    }

    lock->Release();
    *w_out = static_cast<int>(dst_w);
    *h_out = static_cast<int>(dst_h);
    *rgba_out = dst;
    return 1;
}

void shelf_win_free_buf(uint8_t *buf) {
    std::free(buf);
}

} // extern "C"
