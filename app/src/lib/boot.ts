import { api, onEvent } from '../api';
import { useApp } from '../store/app';
import { useDownloads, useLive } from '../store/downloads';
import { applyUi, uiOf } from './theme';

const warn = (what: string) => (e: unknown) => console.warn(`[dm] ${what} failed:`, e);

/** Load state from the backend, keep it live from "dm://event", keep <html> in sync with Settings.ui. */
export function boot(): () => void {
  applyUi(useApp.getState().ui);
  const offUi = useApp.subscribe((s, prev) => s.ui !== prev.ui && applyUi(s.ui));
  const reapply = () => applyUi(useApp.getState().ui);
  const queries = ['(prefers-color-scheme: light)', '(prefers-reduced-transparency: reduce)'].map((q) => matchMedia(q));
  queries.forEach((m) => m.addEventListener?.('change', reapply));

  const off = onEvent((e) => {
    useDownloads.getState().apply(e);
    useLive.getState().apply(e);
    if (e.type === 'settingsChanged') useApp.setState({ settings: e.settings, ui: uiOf(e.settings.ui) });
    else if (e.type === 'queuesChanged') useApp.setState({ queues: e.queues });
    else if (e.type === 'afterDonePending') useApp.setState({ afterDone: { action: e.action, until: Date.now() + e.seconds * 1000 } });
    else if (e.type === 'capture') useApp.setState((s) => ({ captures: [...s.captures, e.request] }));
    else if (e.type === 'toolUpdated') useApp.setState({ notice: `${e.name} updated to ${e.version}` });
  });

  api.getSettings().then((s) => useApp.setState({ settings: s, ui: uiOf(s.ui) }), warn('get_settings'));
  api.listDownloads().then((l) => useDownloads.getState().setAll(l), warn('list_downloads'));
  api.listQueues().then((q) => useApp.setState({ queues: q }), warn('list_queues'));
  refreshBrowser();

  return () => {
    off();
    offUi();
    queries.forEach((m) => m.removeEventListener?.('change', reapply));
  };
}

export const refreshBrowser = () =>
  api.browserStatus().then((b) => useApp.setState({ browser: b }), warn('browser_status'));
