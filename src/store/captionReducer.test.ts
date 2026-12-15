import { describe, expect, it } from 'vitest';
import {
  applyTranscriptEvent,
  clearTranscripts,
  INITIAL_TRANSCRIPTS,
  swapPaneTranscripts,
} from './captionReducer';

describe('captionReducer', () => {
  it('updates interim text on active pane and promotes to committed on final', () => {
    const s1 = applyTranscriptEvent(INITIAL_TRANSCRIPTS, {
      pane: 'a',
      language: 'es-419',
      text: 'Hola buenos',
      isFinal: false,
      speechFinal: false,
    });
    expect(s1.a.interimText).toBe('Hola buenos');
    expect(s1.a.committedLines).toEqual([]);

    const s2 = applyTranscriptEvent(s1, {
      pane: 'a',
      language: 'es-419',
      text: 'Hola, buenos días.',
      isFinal: true,
      speechFinal: true,
    });
    expect(s2.a.interimText).toBe('');
    expect(s2.a.committedLines).toEqual(['Hola, buenos días.']);
    expect(s2.b.committedLines).toEqual([]);
  });

  it('swaps and clears pane transcripts cleanly', () => {
    const s1 = applyTranscriptEvent(INITIAL_TRANSCRIPTS, {
      pane: 'a',
      language: 'es-419',
      text: 'Texto español',
      isFinal: true,
      speechFinal: true,
    });
    const s2 = applyTranscriptEvent(s1, {
      pane: 'b',
      language: 'en-US',
      text: 'English text',
      isFinal: true,
      speechFinal: true,
    });

    const swapped = swapPaneTranscripts(s2);
    expect(swapped.a.committedLines).toEqual(['English text']);
    expect(swapped.b.committedLines).toEqual(['Texto español']);

    const cleared = clearTranscripts();
    expect(cleared.a.committedLines).toEqual([]);
    expect(cleared.b.committedLines).toEqual([]);
  });
});
