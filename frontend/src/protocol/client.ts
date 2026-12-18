// Connessione WebSocket: richieste con risposta, eventi e riconnessione.

export class BackendError extends Error {
  constructor(
    readonly code: string,
    message: string,
  ) {
    super(message);
  }
}

type Pending = { resolve: (value: any) => void; reject: (error: Error) => void };

function readToken(): string {
  const match = location.hash.match(/token=([^&]+)/);
  if (match) {
    sessionStorage.setItem("token", match[1]);
    history.replaceState(null, "", location.pathname);
  }
  return sessionStorage.getItem("token") ?? "";
}

export const token = readToken();

export class Client {
  private socket: WebSocket | null = null;
  private nextId = 1;
  private pending = new Map<number, Pending>();
  private listeners = new Map<string, ((data: any) => void)[]>();
  private queue: string[] = [];
  private connectedBefore = false;

  /** Richiamata dopo una riconnessione, per ripristinare lo stato. */
  onReconnect: () => void = () => {};
  onStatus: (connected: boolean) => void = () => {};

  connect(): void {
    const scheme = location.protocol === "https:" ? "wss" : "ws";
    const socket = new WebSocket(`${scheme}://${location.host}/ws?token=${token}`);
    socket.onopen = () => {
      this.socket = socket;
      this.onStatus(true);
      if (this.connectedBefore) this.onReconnect();
      this.connectedBefore = true;
      for (const message of this.queue.splice(0)) socket.send(message);
    };
    socket.onmessage = (event) => this.receive(JSON.parse(event.data));
    socket.onclose = () => {
      this.socket = null;
      this.onStatus(false);
      for (const p of this.pending.values()) {
        p.reject(new BackendError("disconnected", "connessione persa"));
      }
      this.pending.clear();
      this.queue = [];
      setTimeout(() => this.connect(), 1000);
    };
  }

  request<T = any>(method: string, params: unknown = {}): Promise<T> {
    const id = this.nextId++;
    const message = JSON.stringify({ id, method, params });
    return new Promise<T>((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      if (this.socket?.readyState === WebSocket.OPEN) this.socket.send(message);
      else this.queue.push(message);
    });
  }

  on(event: string, listener: (data: any) => void): void {
    const list = this.listeners.get(event) ?? [];
    list.push(listener);
    this.listeners.set(event, list);
  }

  private receive(message: any): void {
    if (message.event) {
      for (const listener of this.listeners.get(message.event) ?? []) listener(message.data);
      return;
    }
    const pending = this.pending.get(message.id);
    if (!pending) return;
    this.pending.delete(message.id);
    if (message.error) pending.reject(new BackendError(message.error.code, message.error.message));
    else pending.resolve(message.result);
  }
}

export const client = new Client();
