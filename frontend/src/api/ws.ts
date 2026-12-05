type Listener = (payload: unknown) => void;

export type MultiplexWsRole = 'core' | 'file-engine';

type MultiplexWsOptions = {
  /**
   * Two different sockets on two processes (Wesley + Hayden confirmed):
   * - core → Hayden root WS /ws (official-shell events)
   * - file-engine → Wesley /v1/ws (waveforms / engine.state)
   * Never collapse these into one connection.
   */
  role: MultiplexWsRole;
};

const CORE_SUBSCRIBE_EVENTS = [
  'official-player.state',
  'playback.layer',
  'playback.engineSwitching',
  'auth.status',
  'quota.status',
  'library.changed',
] as const;

/**
 * Lightweight multiplexed WebSocket client.
 * Core events: `{ type: 'event', event: '...', data }` or tagged WsEvent.
 * File-engine events: `{ type: 'engine.state', data: {...} }`.
 */
export class MultiplexWs {
  private url: string;
  private role: MultiplexWsRole;
  private socket: WebSocket | null = null;
  private listeners = new Map<string, Set<Listener>>();
  private reconnectTimer: ReturnType<typeof setTimeout> | null = null;
  private closed = false;
  private pingTimer: ReturnType<typeof setInterval> | null = null;
  private ignoreClose = false;

  constructor(url: string, options: MultiplexWsOptions) {
    this.url = url;
    this.role = options.role;
  }

  connect() {
    if (this.closed || typeof WebSocket === 'undefined') return;
    if (
      this.socket &&
      (this.socket.readyState === WebSocket.OPEN ||
        this.socket.readyState === WebSocket.CONNECTING)
    ) {
      return;
    }

    try {
      this.socket = new WebSocket(this.url);
    } catch {
      this.scheduleReconnect();
      return;
    }

    this.socket.onopen = () => {
      // Only Hayden's core socket uses the official-shell subscribe handshake.
      // Wesley's file-engine /v1/ws pushes engine.state without that subscribe.
      if (this.role === 'core') {
        this.socket?.send(
          JSON.stringify({
            type: 'subscribe',
            events: [...CORE_SUBSCRIBE_EVENTS],
          })
        );
      }
      this.pingTimer = setInterval(() => {
        this.socket?.send(
          JSON.stringify({ type: 'ping', timestamp: Date.now() })
        );
      }, 25000);
    };

    this.socket.onmessage = (event) => {
      try {
        const message = JSON.parse(String(event.data));
        this.dispatch(message);
      } catch {
        // ignore malformed frames
      }
    };

    this.socket.onclose = () => {
      if (this.pingTimer) clearInterval(this.pingTimer);
      this.pingTimer = null;
      if (this.ignoreClose) {
        this.ignoreClose = false;
        return;
      }
      this.scheduleReconnect();
    };

    this.socket.onerror = () => {
      this.socket?.close();
    };
  }

  private scheduleReconnect() {
    if (this.closed || this.reconnectTimer) return;
    this.reconnectTimer = setTimeout(() => {
      this.reconnectTimer = null;
      this.connect();
    }, 2000);
  }

  private dispatch(message: unknown) {
    if (!message || typeof message !== 'object') return;
    const msg = message as Record<string, unknown>;

    // Core: { type: 'event', event: WsEvent } where WsEvent is tagged
    if (msg.type === 'event' && msg.event && typeof msg.event === 'object') {
      const ev = msg.event as { event?: string; data?: unknown };
      if (ev.event) {
        this.emit(ev.event, ev.data ?? ev);
        return;
      }
    }

    // Core alternate: tagged enum serialized as { event, data }
    if (typeof msg.event === 'string') {
      this.emit(msg.event, msg.data ?? msg);
      return;
    }

    // File engine: { type: 'engine.state', data }
    if (typeof msg.type === 'string') {
      this.emit(msg.type, msg.data ?? msg);
    }
  }

  private emit(channel: string, payload: unknown) {
    this.listeners.get(channel)?.forEach((listener) => listener(payload));
    this.listeners.get('*')?.forEach((listener) =>
      listener({ channel, payload })
    );
  }

  /** Point a later connect at a new engine URL. Used when the shell binds another port. */
  retarget(url: string) {
    if (this.url === url) return;
    this.url = url;
    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer);
      this.reconnectTimer = null;
    }
    if (this.pingTimer) {
      clearInterval(this.pingTimer);
      this.pingTimer = null;
    }
    const socket = this.socket;
    this.socket = null;
    if (socket) {
      this.ignoreClose = true;
      socket.onclose = () => {
        this.ignoreClose = false;
      };
      socket.close();
    }
    if (!this.closed && this.listenerCount() > 0) {
      this.connect();
    }
  }

  private listenerCount(): number {
    let count = 0;
    this.listeners.forEach((set) => {
      count += set.size;
    });
    return count;
  }

  on(channel: string, listener: Listener): () => void {
    if (!this.listeners.has(channel)) this.listeners.set(channel, new Set());
    this.listeners.get(channel)!.add(listener);
    this.connect();
    return () => this.listeners.get(channel)?.delete(listener);
  }

  close() {
    this.closed = true;
    if (this.reconnectTimer) clearTimeout(this.reconnectTimer);
    if (this.pingTimer) clearInterval(this.pingTimer);
    this.socket?.close();
    this.socket = null;
  }
}
