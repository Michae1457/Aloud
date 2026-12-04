type Listener = (payload: unknown) => void;

/**
 * Lightweight multiplexed WebSocket client.
 * Core events: `{ type: 'event', event: '...', data }` or tagged WsEvent.
 * File-engine events: `{ type: 'engine.state', data: {...} }`.
 */
export class MultiplexWs {
  private url: string;
  private socket: WebSocket | null = null;
  private listeners = new Map<string, Set<Listener>>();
  private reconnectTimer: ReturnType<typeof setTimeout> | null = null;
  private closed = false;
  private pingTimer: ReturnType<typeof setInterval> | null = null;

  constructor(url: string) {
    this.url = url;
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
      this.socket?.send(
        JSON.stringify({
          type: 'subscribe',
          events: [
            'official-player.state',
            'playback.layer',
            'playback.engineSwitching',
            'auth.status',
            'quota.status',
            'library.changed',
          ],
        })
      );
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
