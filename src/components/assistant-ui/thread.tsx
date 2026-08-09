import type { TextMessagePartProps } from '@assistant-ui/react';
import {
  ActionBarPrimitive,
  AuiIf,
  BranchPickerPrimitive,
  ComposerPrimitive,
  MessagePrimitive,
  ThreadPrimitive,
  useAuiState,
} from '@assistant-ui/react';
import {
  AlertCircle,
  ArrowDownIcon,
  ArrowUpIcon,
  CheckIcon,
  ChevronLeftIcon,
  ChevronRightIcon,
  CopyIcon,
  Loader2,
  RotateCcw,
  SquareIcon,
} from 'lucide-react';
import type { FC } from 'react';
import { MarkdownText } from '@/components/assistant-ui/markdown-text';
import { ModelSelector } from '@/components/assistant-ui/model-selector';
import { PageLink } from '@/components/assistant-ui/page-link';
import { TiptapPageMentionInput } from '@/components/assistant-ui/tiptap-page-mention-input';
import { ToolFallback } from '@/components/assistant-ui/tool-fallback';
import { TooltipIconButton } from '@/components/assistant-ui/tooltip-icon-button';
import { Button } from '@/components/ui/button';
import { cn } from '@/lib/utils';

interface ThreadProps {
  selectedModel: string;
  onModelChange: (model: string) => void;
  processingFailed?: boolean;
  errorDetails?: string | null;
  onRetry?: () => void;
  isRetrying?: boolean;
}

export const Thread: FC<ThreadProps> = ({
  selectedModel,
  onModelChange,
  processingFailed,
  errorDetails,
  onRetry,
  isRetrying,
}) => {
  return (
    <ThreadPrimitive.Root
      className="aui-root aui-thread-root @container flex h-full flex-col bg-background"
      style={{
        ['--thread-max-width' as string]: '44rem',
      }}
    >
      <ThreadPrimitive.Viewport
        turnAnchor="top"
        className="aui-thread-viewport relative flex flex-1 flex-col overflow-x-auto overflow-y-scroll scroll-smooth px-4 pt-4"
      >
        {processingFailed ? (
          <FailedBanner
            errorDetails={errorDetails}
            onRetry={onRetry}
            isRetrying={isRetrying}
          />
        ) : (
          <AuiIf condition={(s) => s.thread.isEmpty}>
            <ThreadWelcome />
          </AuiIf>
        )}

        <ThreadPrimitive.Messages
          components={{
            UserMessage,
            EditComposer,
            AssistantMessage,
          }}
        />

        <ThreadPrimitive.ViewportFooter className="aui-thread-viewport-footer sticky bottom-0 mx-auto mt-auto flex w-full max-w-(--thread-max-width) flex-col gap-4 overflow-visible rounded-t-3xl bg-background pb-4 md:pb-6">
          <ThreadScrollToBottom />
          <Composer
            selectedModel={selectedModel}
            onModelChange={onModelChange}
            processingFailed={processingFailed}
          />
        </ThreadPrimitive.ViewportFooter>
      </ThreadPrimitive.Viewport>
    </ThreadPrimitive.Root>
  );
};

const ThreadScrollToBottom: FC = () => {
  return (
    <ThreadPrimitive.ScrollToBottom asChild>
      <TooltipIconButton
        tooltip="Scroll to bottom"
        variant="outline"
        className="aui-thread-scroll-to-bottom absolute -top-12 z-10 self-center rounded-full p-4 disabled:invisible dark:bg-background dark:hover:bg-accent"
      >
        <ArrowDownIcon strokeWidth={2} className="size-3.5" />
      </TooltipIconButton>
    </ThreadPrimitive.ScrollToBottom>
  );
};

const ThreadWelcome: FC = () => {
  return (
    <div className="aui-thread-welcome-root mx-auto my-auto flex w-full max-w-(--thread-max-width) grow flex-col">
      <div className="aui-thread-welcome-center flex w-full grow flex-col items-center justify-center">
        <div className="aui-thread-welcome-message flex size-full flex-col justify-center px-4">
          <h1 className="aui-thread-welcome-message-inner fade-in slide-in-from-bottom-1 animate-in fill-mode-both font-semibold text-2xl duration-200">
            Hello there!
          </h1>
          <p className="aui-thread-welcome-message-inner fade-in slide-in-from-bottom-1 animate-in fill-mode-both text-muted-foreground text-xl delay-75 duration-200">
            Ask me anything about the document.
          </p>
        </div>
      </div>
    </div>
  );
};

/** Extracts the raw error string from the `{"error": "..."}` JSON stored in `documents.error_details`. */
const extractRawError = (
  errorDetails: string | null | undefined
): string | null => {
  if (!errorDetails) return null;
  try {
    const parsed = JSON.parse(errorDetails);
    if (parsed && typeof parsed.error === 'string') return parsed.error;
  } catch {
    // Not JSON (or malformed) — fall through and show the raw string as-is.
  }
  return errorDetails;
};

/**
 * Maps known backend error signatures to a plain-language explanation.
 *
 * `rawError` is the `{:?}` (Debug) rendering of `OrchestratorError` from
 * `src-tauri/src/pipeline/orchestrator.rs` — every branch here corresponds to
 * one of its variants, so this stays in sync with the actual failure modes
 * instead of guessing. Falls through to a generic message only for truly
 * unrecognized errors.
 */
const humanizeError = (rawError: string): string => {
  // EmbedderError(...) — the embed request itself failed (server down/slow).
  // EmbedServiceUnavailable(...) — the embed server never became ready before we started.
  if (rawError.includes('Embed')) {
    return "The local embedding service didn't respond in time. This is usually transient, so try again below.";
  }
  if (rawError.includes('No text extracted from PDF')) {
    return 'No readable text was found in this PDF. It may be a scanned or image-only document without an OCR text layer, in which case retrying will not help.';
  }
  if (rawError.includes('PdfParserError')) {
    return 'The PDF file could not be read. It may be corrupted, password-protected, or in an unsupported format.';
  }
  if (rawError.includes('ChunkerError')) {
    return "This document's text could not be split up for indexing. Retrying may help.";
  }
  if (rawError.includes('DatabaseError')) {
    return 'A local database error occurred while saving this document. Retrying may help.';
  }
  if (rawError.includes('ConfigError')) {
    return 'A required local component is missing or misconfigured. Try restarting the app before retrying.';
  }
  return 'An unexpected error occurred while processing this document.';
};

const FailedBanner: FC<{
  errorDetails?: string | null;
  onRetry?: () => void;
  isRetrying?: boolean;
}> = ({ errorDetails, onRetry, isRetrying }) => {
  const rawError = extractRawError(errorDetails);

  return (
    <div className="mx-auto my-auto flex w-full max-w-(--thread-max-width) grow flex-col items-center justify-center gap-4 px-4 text-center">
      <div className="flex size-12 items-center justify-center rounded-full bg-red-100 dark:bg-red-950/60">
        <AlertCircle className="size-6 text-red-600 dark:text-red-400" />
      </div>

      {/* Everything below shares one fixed-width column so the centered text,
          the button, and the left-aligned technical details all line up
          against the same edges instead of each shrink-wrapping to its own
          content width. */}
      <div className="flex w-full max-w-sm flex-col items-center gap-4">
        <div className="flex flex-col gap-1.5">
          <h3 className="font-medium text-base text-foreground">
            Processing Failed
          </h3>
          <p className="text-sm text-muted-foreground leading-relaxed">
            {rawError
              ? humanizeError(rawError)
              : "This document couldn't be processed."}
          </p>
        </div>

        {onRetry && (
          <Button
            onClick={onRetry}
            disabled={isRetrying}
            size="sm"
            className="gap-1.5"
          >
            {isRetrying ? (
              <Loader2 className="size-3.5 animate-spin" />
            ) : (
              <RotateCcw className="size-3.5" />
            )}
            {isRetrying ? 'Retrying…' : 'Retry Processing'}
          </Button>
        )}

        {rawError && (
          <details className="w-full text-center">
            <summary className="cursor-pointer text-xs text-muted-foreground hover:text-foreground select-none">
              Show technical details
            </summary>
            <pre className="mt-2 max-h-40 w-full overflow-auto whitespace-pre-wrap break-words rounded-md border bg-muted/50 p-2 text-left text-[11px] text-muted-foreground">
              {rawError}
            </pre>
          </details>
        )}
      </div>
    </div>
  );
};

const Composer: FC<{
  selectedModel: string;
  onModelChange: (model: string) => void;
  processingFailed?: boolean;
}> = ({ selectedModel, onModelChange, processingFailed }) => {
  const disabled = selectedModel === '' || !!processingFailed;
  return (
    <ComposerPrimitive.Root className="aui-composer-root relative flex w-full flex-col">
      <ComposerPrimitive.AttachmentDropzone className="aui-composer-attachment-dropzone flex w-full flex-col rounded-2xl border border-input bg-background px-1 pt-2 outline-none transition-shadow has-[textarea:focus-visible]:border-ring has-[textarea:focus-visible]:ring-2 has-[textarea:focus-visible]:ring-ring/20 data-[dragging=true]:border-ring data-[dragging=true]:border-dashed data-[dragging=true]:bg-accent/50">
        <TiptapPageMentionInput
          placeholder={
            processingFailed
              ? 'Document failed to process. Please delete and re-upload.'
              : disabled
                ? 'No model available. Add one below to start chatting.'
                : 'Send a message... (type @ to cite pages)'
          }
          className="aui-composer-input mb-1 max-h-32 min-h-14 overflow-y-auto w-full resize-none bg-transparent px-4 pt-2 pb-3 text-sm outline-none placeholder:text-muted-foreground focus-visible:ring-0"
          autoFocus={!disabled}
          disabled={disabled}
        />
        <ComposerAction
          selectedModel={selectedModel}
          onModelChange={onModelChange}
          disabled={disabled}
        />
      </ComposerPrimitive.AttachmentDropzone>
    </ComposerPrimitive.Root>
  );
};

const ComposerAction: FC<{
  selectedModel: string;
  onModelChange: (model: string) => void;
  disabled?: boolean;
}> = ({ selectedModel, onModelChange, disabled }) => {
  const isRunning = useAuiState((s) => s.thread.isRunning);

  return (
    <div className="aui-composer-action-wrapper relative mx-2 mb-2 flex items-center justify-between">
      {/* Left side: Model selector */}
      <ModelSelector
        value={selectedModel}
        onValueChange={onModelChange}
        disabled={isRunning}
        className="border-0 hover:bg-accent shadow-none text-xs font-medium"
      />

      {/* Right side: Send/Cancel buttons */}
      <AuiIf condition={(s) => !s.thread.isRunning}>
        <ComposerPrimitive.Send asChild>
          <TooltipIconButton
            tooltip="Send message"
            side="bottom"
            type="submit"
            variant="default"
            size="icon"
            className="aui-composer-send size-8 rounded-full"
            aria-label="Send message"
            disabled={disabled}
          >
            <ArrowUpIcon
              strokeWidth={2}
              className="aui-composer-send-icon size-3.5"
            />
          </TooltipIconButton>
        </ComposerPrimitive.Send>
      </AuiIf>
      <AuiIf condition={(s) => s.thread.isRunning}>
        <ComposerPrimitive.Cancel asChild>
          <Button
            type="button"
            variant="default"
            size="icon"
            className="aui-composer-cancel size-8 rounded-full"
            aria-label="Stop generating"
          >
            <SquareIcon
              strokeWidth={2}
              className="aui-composer-cancel-icon size-3.5 fill-current"
            />
          </Button>
        </ComposerPrimitive.Cancel>
      </AuiIf>
    </div>
  );
};

const AssistantMessage: FC = () => {
  return (
    <MessagePrimitive.Root
      className="aui-assistant-message-root fade-in slide-in-from-bottom-1 relative mx-auto w-full max-w-(--thread-max-width) animate-in py-3 duration-150"
      data-role="assistant"
    >
      <div className="aui-assistant-message-content wrap-break-word px-2 text-foreground text-sm leading-relaxed">
        <MessagePrimitive.Parts
          components={{
            Text: MarkdownText,
            tools: { Fallback: ToolFallback },
          }}
        />
        <MessagePrimitive.Error>
          <div className="aui-message-error-root mt-2 rounded-md border border-destructive bg-destructive/10 p-3 text-destructive text-sm dark:bg-destructive/5 dark:text-red-200">
            <p className="aui-message-error-message line-clamp-2">
              This response failed. Please try again.
            </p>
          </div>
        </MessagePrimitive.Error>
      </div>

      <div className="aui-assistant-message-footer relative mt-1 ml-2 flex min-h-6">
        <BranchPicker />
        <div className="absolute inset-0 flex items-center pointer-events-none">
          <div className="mr-auto *:pointer-events-auto">
            <AssistantActionBar />
          </div>
        </div>
      </div>
    </MessagePrimitive.Root>
  );
};

const AssistantActionBar: FC = () => {
  return (
    <ActionBarPrimitive.Root
      hideWhenRunning
      autohide="not-last"
      autohideFloat="single-branch"
      className="aui-assistant-action-bar-root -ml-1 flex gap-1 text-muted-foreground"
    >
      <ActionBarPrimitive.Copy asChild>
        <TooltipIconButton tooltip="Copy">
          <AuiIf condition={(s) => s.message.isCopied}>
            <CheckIcon
              strokeWidth={2}
              className="size-3.5 hover:text-foreground"
            />
          </AuiIf>
          <AuiIf condition={(s) => !s.message.isCopied}>
            <CopyIcon
              strokeWidth={2}
              className="size-3.5 hover:text-foreground"
            />
          </AuiIf>
        </TooltipIconButton>
      </ActionBarPrimitive.Copy>
      {/* <ActionBarPrimitive.Reload asChild>
        <TooltipIconButton tooltip="Refresh">
          <RefreshCwIcon
            strokeWidth={2}
            className="size-3.5 hover:text-foreground"
          />
        </TooltipIconButton>
      </ActionBarPrimitive.Reload> */}
    </ActionBarPrimitive.Root>
  );
};

const UserMessageText: FC<TextMessagePartProps> = ({ text }) => {
  // Split on citations (@N) AND newlines so both are rendered correctly.
  // The capturing group keeps the matched delimiters as elements in the array.
  const parts = text.split(/(@\d+|\n)/g);
  return (
    <>
      {parts.map((part, i) => {
        if (part === '\n') {
          // biome-ignore lint/suspicious/noArrayIndexKey: split parts have no stable identity
          return <br key={i} />;
        }
        const match = part.match(/^@(\d+)$/);
        if (match) {
          // biome-ignore lint/suspicious/noArrayIndexKey: split parts have no stable identity
          return <PageLink key={i} page={Number(match[1])} />;
        }
        // biome-ignore lint/suspicious/noArrayIndexKey: split parts have no stable identity
        return part ? <span key={i}>{part}</span> : null;
      })}
    </>
  );
};

const UserMessage: FC = () => {
  return (
    <MessagePrimitive.Root
      className="aui-user-message-root fade-in slide-in-from-bottom-1 mx-auto grid w-full max-w-(--thread-max-width) animate-in auto-rows-auto grid-cols-[minmax(72px,1fr)_auto] content-start gap-y-2 px-2 py-3 duration-150 [&:where(>*)]:col-start-2"
      data-role="user"
    >
      <div className="aui-user-message-content-wrapper relative col-start-2 min-w-0">
        <div className="aui-user-message-content wrap-break-word rounded-2xl bg-muted px-4 py-2.5 text-foreground text-sm">
          <MessagePrimitive.Parts components={{ Text: UserMessageText }} />
        </div>
        <div className="aui-user-action-bar-wrapper absolute top-1/2 left-0 -translate-x-full -translate-y-1/2 pr-2">
          <UserActionBar />
        </div>
      </div>

      <BranchPicker className="aui-user-branch-picker col-span-full col-start-1 row-start-3 -mr-1 justify-end" />
    </MessagePrimitive.Root>
  );
};

const UserActionBar: FC = () => {
  return (
    <ActionBarPrimitive.Root
      hideWhenRunning
      autohide="not-last"
      className="aui-user-action-bar-root flex flex-col items-end"
    >
      {/* <ActionBarPrimitive.Edit asChild>
        <TooltipIconButton tooltip="Edit" className="aui-user-action-edit p-4">
          <PencilIcon strokeWidth={2} className="size-3.5" />
        </TooltipIconButton>
      </ActionBarPrimitive.Edit> */}
    </ActionBarPrimitive.Root>
  );
};

const EditComposer: FC = () => {
  return (
    <MessagePrimitive.Root className="aui-edit-composer-wrapper mx-auto flex w-full max-w-(--thread-max-width) flex-col px-2 py-3">
      <ComposerPrimitive.Root className="aui-edit-composer-root ml-auto flex w-full max-w-[85%] flex-col rounded-2xl bg-muted">
        <ComposerPrimitive.Input
          className="aui-edit-composer-input min-h-14 w-full resize-none bg-transparent p-4 text-foreground text-sm outline-none"
          autoFocus
        />
        <div className="aui-edit-composer-footer mx-3 mb-3 flex items-center gap-2 self-end">
          <ComposerPrimitive.Cancel asChild>
            <Button variant="ghost" size="sm">
              Cancel
            </Button>
          </ComposerPrimitive.Cancel>
          <ComposerPrimitive.Send asChild>
            <Button size="sm">Update</Button>
          </ComposerPrimitive.Send>
        </div>
      </ComposerPrimitive.Root>
    </MessagePrimitive.Root>
  );
};

const BranchPicker: FC<BranchPickerPrimitive.Root.Props> = ({
  className,
  ...rest
}) => {
  return (
    <BranchPickerPrimitive.Root
      hideWhenSingleBranch
      className={cn(
        'aui-branch-picker-root mr-2 -ml-2 inline-flex items-center text-muted-foreground text-xs',
        className
      )}
      {...rest}
    >
      <BranchPickerPrimitive.Previous asChild>
        <TooltipIconButton tooltip="Previous">
          <ChevronLeftIcon strokeWidth={2} className="size-3.5" />
        </TooltipIconButton>
      </BranchPickerPrimitive.Previous>
      <span className="aui-branch-picker-state font-medium">
        <BranchPickerPrimitive.Number /> / <BranchPickerPrimitive.Count />
      </span>
      <BranchPickerPrimitive.Next asChild>
        <TooltipIconButton tooltip="Next">
          <ChevronRightIcon strokeWidth={2} className="size-3.5" />
        </TooltipIconButton>
      </BranchPickerPrimitive.Next>
    </BranchPickerPrimitive.Root>
  );
};
