import { useEffect, useState } from 'react';
import { api, windowAction } from './api';
import type { CaptureRequest } from './api/types';
import { AddDialog } from './screens/AddDialog';
import { Dropzone, Mini } from './screens/Desktop';
import { Main } from './screens/Main';
import { Progress } from './screens/Progress';
import { SettingsScreen } from './screens/Settings';
import { Video } from './screens/Video';

/** "#/progress/12" -> ["progress", "12"]; falls back to the Tauri window label ("progress-12"). */
export function parseRoute(hash: string, label?: string): [string, string?] {
  const h = hash.replace(/^#\/?/, '');
  if (h) {
    const [name, ...rest] = h.split('/');
    return [name, rest.join('/') || undefined];
  }
  const m = label?.match(/^(progress|capture)-(.+)$/);
  return m ? [m[1], m[2]] : [label ?? 'main'];
}

const tauriLabel = () => (window as unknown as { __TAURI_INTERNALS__?: { metadata?: { currentWindow?: { label?: string } } } }).__TAURI_INTERNALS__?.metadata?.currentWindow?.label;

const closeWindow = () => void windowAction('close');

/** A capture/video window opened by the shell missed the Capture event: load its request. */
function useCapture(requestId?: string) {
  const [req, setReq] = useState<CaptureRequest | null | undefined>(requestId ? undefined : null);
  useEffect(() => {
    if (requestId) api.getCapture(requestId).then(setReq, () => setReq(null));
  }, [requestId]);
  return req;
}

function CaptureWindow({ id }: { id: string }) {
  const req = useCapture(id);
  if (req === undefined) return null;
  if (!req) return <Gone />;
  const done = (accepted: boolean) => { if (!accepted) void api.answerCapture(id, false); closeWindow(); };
  return <AddDialog capture={req} onClose={done} />;
}

function VideoWindow({ id }: { id?: string }) {
  const req = useCapture(id);
  const [hand] = useState(() => {
    const raw = localStorage.getItem('dm.video.open');
    localStorage.removeItem('dm.video.open');
    return raw ? (JSON.parse(raw) as { url?: string; tab?: 'video' | 'audio' | 'convert' }) : {};
  });
  if (req === undefined) return null;
  if (id && !req) return <Gone />;
  const done = (accepted: boolean) => { if (req && !accepted) void api.answerCapture(req.requestId, false); closeWindow(); };
  return <Video capture={req ?? undefined} url={hand.url} tab={hand.tab} onClose={done} />;
}

function Gone() {
  return (
    <div className="dialog-win"><div className="dialog-body glass-strong pad col gap10">
      <p>This request was already answered or has expired.</p>
      <button className="btn" onClick={closeWindow}>Close</button>
    </div></div>
  );
}

export function App() {
  const [route, setRoute] = useState(() => parseRoute(location.hash, tauriLabel()));
  useEffect(() => {
    const on = () => setRoute(parseRoute(location.hash, tauriLabel()));
    window.addEventListener('hashchange', on);
    return () => window.removeEventListener('hashchange', on);
  }, []);
  const [name, param] = route;
  useEffect(() => { document.documentElement.setAttribute('data-route', name); }, [name]);
  switch (name) {
    case 'progress':
      return <Progress id={Number(param)} />;
    case 'capture':
      return <CaptureWindow id={param ?? ''} />;
    case 'video':
      return <VideoWindow id={param} />;
    case 'settings':
      return <SettingsScreen />;
    case 'mini':
      return <Mini />;
    case 'dropzone':
      return <Dropzone />;
    default:
      return <Main />;
  }
}
