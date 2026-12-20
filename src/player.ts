import Hls from 'hls.js';

export class VideoPlayerController {
  private hls: Hls | null = null;
  private video: HTMLVideoElement | null = null;
  private boundKeyHandler: ((e: KeyboardEvent) => void) | null = null;

  attach(
    video: HTMLVideoElement,
    onKeyShortcut: (key: string) => void,
  ): void {
    this.detach();
    this.video = video;
    this.boundKeyHandler = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === 'INPUT' ||
          target.tagName === 'TEXTAREA' ||
          target.tagName === 'SELECT')
      ) {
        return;
      }
      if (
        [' ', 'ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'f', 'F', 'm', 'M'].includes(
          e.key,
        )
      ) {
        e.preventDefault();
        onKeyShortcut(e.key);
      }
    };
    window.addEventListener('keydown', this.boundKeyHandler);
  }

  detach(): void {
    this.destroyHls();
    if (this.boundKeyHandler) {
      window.removeEventListener('keydown', this.boundKeyHandler);
      this.boundKeyHandler = null;
    }
    if (this.video) {
      this.video.pause();
      this.video.removeAttribute('src');
      this.video.load();
      this.video = null;
    }
  }

  private destroyHls(): void {
    if (this.hls) {
      try {
        this.hls.destroy();
      } catch {
        // ignore
      }
      this.hls = null;
    }
  }

  loadSource(
    playUrl: string,
    isHls: boolean,
    opts: {
      startAt?: number;
      speed?: number;
      volume?: number;
      onReady?: () => void;
      onError?: (msg: string) => void;
    } = {},
  ): void {
    const video = this.video;
    if (!video) return;
    this.destroyHls();

    if (typeof opts.volume === 'number') {
      video.volume = Math.max(0, Math.min(1, opts.volume));
    }

    const startPlayback = () => {
      if (opts.startAt && opts.startAt > 2) {
        try {
          video.currentTime = opts.startAt;
        } catch {
          // ignore
        }
      }
      if (opts.speed) {
        video.playbackRate = opts.speed;
      }
      opts.onReady?.();
      video.play().catch(() => {
        // autoplay may be blocked until user clicks play
      });
    };

    if (isHls && Hls.isSupported()) {
      const hls = new Hls({
        enableWorker: true,
        maxBufferLength: 30,
        backBufferLength: 30,
        lowLatencyMode: false,
        fragLoadingTimeOut: 20000,
        manifestLoadingTimeOut: 15000,
      });
      this.hls = hls;
      let fatalNetworkRetries = 0;

      hls.loadSource(playUrl);
      hls.attachMedia(video);
      hls.on(Hls.Events.MANIFEST_PARSED, () => {
        startPlayback();
      });
      hls.on(Hls.Events.ERROR, (_evt, data) => {
        if (!data.fatal) return;
        if (data.type === Hls.ErrorTypes.NETWORK_ERROR && fatalNetworkRetries < 2) {
          fatalNetworkRetries += 1;
          hls.startLoad();
        } else if (data.type === Hls.ErrorTypes.MEDIA_ERROR) {
          hls.recoverMediaError();
        } else {
          opts.onError?.(`HLS 播放失败: ${data.details || data.type}`);
        }
      });
    } else {
      video.src = playUrl;
      const onLoaded = () => {
        video.removeEventListener('loadedmetadata', onLoaded);
        startPlayback();
      };
      const onErr = () => {
        video.removeEventListener('error', onErr);
        opts.onError?.('视频加载失败，请尝试切换线路/源或使用 WebView 嗅探');
      };
      video.addEventListener('loadedmetadata', onLoaded);
      video.addEventListener('error', onErr);
    }
  }
}

export function formatTime(secs: number): string {
  if (!Number.isFinite(secs) || secs < 0) return '00:00';
  const total = Math.floor(secs);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const mm = String(m).padStart(2, '0');
  const ss = String(s).padStart(2, '0');
  return h > 0 ? `${h}:${mm}:${ss}` : `${mm}:${ss}`;
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB'];
  let idx = 0;
  let val = bytes;
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024;
    idx += 1;
  }
  return `${val.toFixed(idx === 0 ? 0 : 1)} ${units[idx]}`;
}
