// Browser glue shared by the background, content script and popup.

declare const __TARGET__: 'chromium' | 'firefox';
export const TARGET = __TARGET__;

/** Firefox's promise-based `browser` has the same shape as Chrome's MV3 `chrome`. */
export const api: typeof chrome = (globalThis as { browser?: typeof chrome }).browser ?? chrome;

export const HOST_NAME = 'com.dm.host';

export interface HostReply {
  ok: boolean;
  error?: string;
  [k: string]: unknown;
}

/**
 * One request over its own native port (the contract has no request ids). An open port
 * also keeps the MV3 service worker alive while the app's Capture dialog waits.
 */
export function nativeRequest(msg: object, timeoutMs: number): Promise<HostReply> {
  return new Promise((resolve, reject) => {
    let port: chrome.runtime.Port;
    try {
      port = api.runtime.connectNative(HOST_NAME);
    } catch (e) {
      reject(e);
      return;
    }
    const timer = setTimeout(() => {
      port.disconnect();
      reject(new Error('timeout'));
    }, timeoutMs);
    port.onMessage.addListener((reply: HostReply) => {
      clearTimeout(timer);
      port.disconnect();
      resolve(reply);
    });
    port.onDisconnect.addListener((p) => {
      clearTimeout(timer);
      const err = (p as { error?: { message?: string } }).error?.message ?? api.runtime.lastError?.message;
      reject(new Error(err ?? 'native host disconnected'));
    });
    port.postMessage(msg);
  });
}
