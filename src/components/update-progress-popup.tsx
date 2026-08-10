import { CheckCircle2, X } from 'lucide-react';
import { formatBytes } from '@/components/onboarding/constants';
import { Button } from '@/components/ui/button';
import { Progress } from '@/components/ui/progress';

interface UpdateProgressPopupProps {
  version: string;
  status: 'available' | 'downloading' | 'ready';
  downloaded: number;
  total: number;
  error?: string | null;
  onInstall: () => void;
  onRestart: () => void;
  onClose?: () => void;
}

export function UpdateProgressPopup({
  version,
  status,
  downloaded,
  total,
  error,
  onInstall,
  onRestart,
  onClose,
}: UpdateProgressPopupProps) {
  const pct = total > 0 ? (downloaded / total) * 100 : 0;

  return (
    <div className="animate-in fade-in-0 slide-in-from-top-4 fixed right-4 top-4 z-50 w-72 rounded-xl border bg-card p-4 shadow-lg duration-200">
      <div className="space-y-2">
        <div className="flex items-center justify-between">
          <p className="truncate text-sm font-medium leading-none">
            MiniClue {version}
          </p>
          {status !== 'downloading' && onClose && (
            <button
              type="button"
              onClick={onClose}
              className="text-muted-foreground hover:text-foreground -mr-1 ml-2 shrink-0 rounded p-0.5 transition-colors"
              aria-label="Dismiss"
            >
              <X className="size-3.5" />
            </button>
          )}
        </div>

        {status === 'available' && (
          <div className="flex items-center justify-between gap-2">
            <span className="text-muted-foreground text-xs">
              {error ?? 'A new version is available'}
            </span>
            <Button size="sm" className="h-7 shrink-0" onClick={onInstall}>
              {error ? 'Retry' : 'Update'}
            </Button>
          </div>
        )}

        {status === 'downloading' && (
          <>
            <div className="flex items-center justify-between">
              <span className="text-muted-foreground text-xs">
                Downloading…
              </span>
              {total > 0 && (
                <span className="text-muted-foreground shrink-0 tabular-nums text-xs">
                  {formatBytes(downloaded)} / {formatBytes(total)}
                </span>
              )}
            </div>
            <Progress value={pct} className="h-1.5" />
          </>
        )}

        {status === 'ready' && (
          <div className="flex items-center justify-between gap-2">
            <span className="flex items-center gap-1.5 text-xs text-green-600 dark:text-green-400">
              <CheckCircle2 className="size-3.5 shrink-0" />
              Ready to install
            </span>
            <Button size="sm" className="h-7 shrink-0" onClick={onRestart}>
              Restart
            </Button>
          </div>
        )}
      </div>
    </div>
  );
}
