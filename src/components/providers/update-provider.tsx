import { relaunch } from '@tauri-apps/plugin-process';
import { check, type Update } from '@tauri-apps/plugin-updater';
import * as React from 'react';
import { UpdateProgressPopup } from '@/components/update-progress-popup';

/**
 * Checks for an app update once on startup and, if the user opts in,
 * downloads it and prompts a restart to finish installing.
 */
export function UpdateProvider({ children }: { children: React.ReactNode }) {
  const [update, setUpdate] = React.useState<Update | null>(null);
  const [status, setStatus] = React.useState<
    'available' | 'downloading' | 'ready'
  >('available');
  const [downloaded, setDownloaded] = React.useState(0);
  const [total, setTotal] = React.useState(0);
  const [dismissed, setDismissed] = React.useState(false);
  const [error, setError] = React.useState<string | null>(null);

  React.useEffect(() => {
    check()
      .then((result) => {
        if (result) setUpdate(result);
      })
      .catch((e) => console.error('Update check failed:', e));
  }, []);

  const handleInstall = React.useCallback(async () => {
    if (!update) return;
    setStatus('downloading');
    setError(null);
    try {
      await update.downloadAndInstall((event) => {
        if (event.event === 'Started') {
          setTotal(event.data.contentLength ?? 0);
        } else if (event.event === 'Progress') {
          setDownloaded((prev) => prev + event.data.chunkLength);
        }
      });
      setStatus('ready');
    } catch (e) {
      console.error('Update download/install failed:', e);
      setStatus('available');
      setDownloaded(0);
      setTotal(0);
      setError('Update failed. Please try again.');
    }
  }, [update]);

  const showPopup = update !== null && !dismissed;

  return (
    <>
      {children}
      {showPopup && (
        <UpdateProgressPopup
          version={update.version}
          status={status}
          downloaded={downloaded}
          total={total}
          error={error}
          onInstall={handleInstall}
          onRestart={() => void relaunch()}
          onClose={() => setDismissed(true)}
        />
      )}
    </>
  );
}
