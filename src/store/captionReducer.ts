import type { PaneId, PaneTranscriptState, TranscriptEvent } from '../types/captions';

export type BilingualTranscripts = Record<PaneId, PaneTranscriptState>;

export const INITIAL_TRANSCRIPTS: BilingualTranscripts = {
  a: { committedLines: [], interimText: '' },
  b: { committedLines: [], interimText: '' },
};

const MAX_HISTORY_SEGMENTS = 120;

export function applyTranscriptEvent(
  prev: BilingualTranscripts,
  event: TranscriptEvent,
): BilingualTranscripts {
  const trimmed = event.text.trim();
  if (!trimmed) {
    return prev;
  }

  const paneState = prev[event.pane];
  if (event.isFinal) {
    const nextCommitted = [...paneState.committedLines, trimmed].slice(-MAX_HISTORY_SEGMENTS);
    return {
      ...prev,
      [event.pane]: {
        committedLines: nextCommitted,
        interimText: '',
      },
    };
  }

  return {
    ...prev,
    [event.pane]: {
      ...paneState,
      interimText: trimmed,
    },
  };
}

export function clearTranscripts(): BilingualTranscripts {
  return {
    a: { committedLines: [], interimText: '' },
    b: { committedLines: [], interimText: '' },
  };
}

export function swapPaneTranscripts(prev: BilingualTranscripts): BilingualTranscripts {
  return {
    a: prev.b,
    b: prev.a,
  };
}
