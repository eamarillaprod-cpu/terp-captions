import { useCallback, useEffect, useState } from 'react';
import { ArrowLeftRight, Check, Copy, Search } from 'lucide-react';
import {
  fetchInitialTranslationQuery,
  fetchSettings,
  subscribeTranslatorQuery,
  translateText,
  closeWindow,
} from '../services/tauriBridge';
import {
  getLanguageMeta,
  type TranslationProviderKind,
  type TranslationResult,
} from '../types/captions';

const PROVIDERS: { id: TranslationProviderKind; label: string }[] = [
  { id: 'offline', label: 'Offline' },
  { id: 'free_api', label: 'API Gratis' },
];

export function TranslatorWindow() {
  const [queryText, setQueryText] = useState('');
  const [sourceLang, setSourceLang] = useState('en-US');
  const [targetLang, setTargetLang] = useState('es-419');
  const [provider, setProvider] = useState<TranslationProviderKind>('offline');
  const [result, setResult] = useState<TranslationResult | null>(null);
  const [loading, setLoading] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [copiedKey, setCopiedKey] = useState<string | null>(null);

  const runTranslate = useCallback(
    async (text: string, src: string, dst: string, prov: TranslationProviderKind) => {
      const trimmed = text.trim();
      if (!trimmed) {
        setResult(null);
        setErrorMsg(null);
        return;
      }
      setLoading(true);
      setErrorMsg(null);
      try {
        const res = await translateText({
          text: trimmed,
          sourceLang: src,
          targetLang: dst,
          providerOverride: prov,
        });
        setResult(res);
      } catch (err) {
        setErrorMsg(err instanceof Error ? err.message : String(err));
        setResult(null);
      } finally {
        setLoading(false);
      }
    },
    [],
  );

  useEffect(() => {
    (async () => {
      const [settings, initial] = await Promise.all([
        fetchSettings(),
        fetchInitialTranslationQuery(),
      ]);
      const initialProvider = settings.translation_provider ?? 'offline';
      setProvider(initialProvider);
      if (initial) {
        setQueryText(initial.text);
        setSourceLang(initial.sourceLang);
        setTargetLang(initial.targetLang);
        void runTranslate(initial.text, initial.sourceLang, initial.targetLang, initialProvider);
      }
    })();
  }, [runTranslate]);

  useEffect(() => {
    let cleanup: (() => void) | undefined;
    subscribeTranslatorQuery((q) => {
      setQueryText(q.text);
      setSourceLang(q.sourceLang);
      setTargetLang(q.targetLang);
      void runTranslate(q.text, q.sourceLang, q.targetLang, provider);
    }).then((unlisten) => {
      cleanup = unlisten;
    });
    return () => cleanup?.();
  }, [provider, runTranslate]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        void closeWindow();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);

  const handleCopy = async (text: string, key: string) => {
    try {
      await navigator.clipboard.writeText(text);
      setCopiedKey(key);
      window.setTimeout(() => setCopiedKey(null), 1200);
    } catch {
      // ignore clipboard errors
    }
  };

  const srcMeta = getLanguageMeta(sourceLang);
  const dstMeta = getLanguageMeta(targetLang);

  return (
    <div className="flex h-screen w-screen flex-col overflow-hidden bg-[#0f131c] text-slate-50">
      {/* Header: direction + provider switcher */}
      <div className="flex items-center justify-between gap-2 border-b border-white/10 px-4 py-2.5">
        <button
          type="button"
          onClick={() => {
            const nextSrc = targetLang;
            const nextDst = sourceLang;
            setSourceLang(nextSrc);
            setTargetLang(nextDst);
            void runTranslate(queryText, nextSrc, nextDst, provider);
          }}
          title="Invertir dirección de traducción"
          className="inline-flex items-center gap-1.5 rounded-lg border border-white/15 bg-white/5 px-2.5 py-1 text-xs font-semibold text-slate-200 transition-colors hover:bg-white/10"
        >
          <span style={{ color: srcMeta.accentHex }}>{srcMeta.shortLabel}</span>
          <ArrowLeftRight className="h-3 w-3 text-slate-400" />
          <span style={{ color: dstMeta.accentHex }}>{dstMeta.shortLabel}</span>
        </button>

        <div className="flex items-center gap-1 rounded-lg border border-white/10 bg-white/5 p-0.5">
          {PROVIDERS.map((p) => (
            <button
              key={p.id}
              type="button"
              onClick={() => {
                setProvider(p.id);
                void runTranslate(queryText, sourceLang, targetLang, p.id);
              }}
              className={[
                'rounded-md px-2 py-1 text-[11px] font-medium transition-colors',
                provider === p.id
                  ? 'bg-sky-500/25 text-sky-200'
                  : 'text-slate-400 hover:text-slate-200',
              ].join(' ')}
            >
              {p.label}
            </button>
          ))}
        </div>
      </div>

      {/* Search bar */}
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void runTranslate(queryText, sourceLang, targetLang, provider);
        }}
        className="flex items-center gap-2 border-b border-white/10 px-4 py-2.5"
      >
        <input
          type="text"
          value={queryText}
          onChange={(e) => setQueryText(e.target.value)}
          placeholder="Palabra o frase a traducir..."
          autoFocus
          className="flex-1 rounded-lg border border-white/15 bg-slate-900 px-3 py-1.5 text-sm text-slate-100 placeholder:text-slate-500 focus-visible:outline-2 focus-visible:outline-sky-400"
        />
        <button
          type="submit"
          aria-label="Buscar traducción"
          className="inline-flex h-8 items-center gap-1.5 rounded-lg bg-sky-500 px-3 text-xs font-semibold text-slate-950 transition-colors hover:bg-sky-400"
        >
          <Search className="h-3.5 w-3.5" />
          Traducir
        </button>
      </form>

      {/* Results body */}
      <div className="thin-scroll flex-1 overflow-y-auto px-4 py-3 text-sm">
        {loading ? (
          <div className="py-6 text-center text-xs text-slate-400">Buscando traducción...</div>
        ) : null}

        {errorMsg ? (
          <div className="rounded-lg border border-rose-500/40 bg-rose-500/15 px-3 py-2 text-xs text-rose-200">
            {errorMsg}
          </div>
        ) : null}

        {!loading && result ? (
          <div className="flex flex-col gap-3">
            <div className="flex items-center justify-between text-[11px] text-slate-400">
              <span>{result.providerUsed}</span>
            </div>

            {result.primary.length > 0 ? (
              <div className="flex flex-col gap-1.5">
                {result.primary.map((item, idx) => {
                  const key = `p-${idx}`;
                  return (
                    <button
                      key={key}
                      type="button"
                      onClick={() => handleCopy(item.text, key)}
                      className="group flex items-start justify-between gap-2 rounded-xl border border-sky-400/25 bg-sky-500/10 px-3.5 py-2.5 text-left transition-colors hover:bg-sky-500/15"
                    >
                      <div className="min-w-0">
                        <div className="caption-text-selectable text-base font-semibold text-slate-50">
                          {item.text}
                        </div>
                        {item.pos || item.note ? (
                          <div className="mt-0.5 flex flex-wrap gap-1.5 text-[11px] text-slate-400">
                            {item.pos ? (
                              <span className="rounded bg-white/10 px-1.5 py-0.2 uppercase">
                                {item.pos}
                              </span>
                            ) : null}
                            {item.note ? <span>{item.note}</span> : null}
                          </div>
                        ) : null}
                      </div>
                      <span className="mt-0.5 shrink-0 text-slate-400 group-hover:text-sky-300">
                        {copiedKey === key ? (
                          <Check className="h-3.5 w-3.5 text-emerald-400" />
                        ) : (
                          <Copy className="h-3.5 w-3.5" />
                        )}
                      </span>
                    </button>
                  );
                })}
              </div>
            ) : null}

            {result.alternatives.length > 0 ? (
              <div className="flex flex-col gap-1.5">
                <div className="text-[11px] font-semibold tracking-wider text-slate-400 uppercase">
                  Alternativas y equivalencias
                </div>
                <div className="flex flex-col gap-1">
                  {result.alternatives.map((item, idx) => {
                    const key = `a-${idx}`;
                    return (
                      <button
                        key={key}
                        type="button"
                        onClick={() => handleCopy(item.text, key)}
                        className="group flex items-center justify-between gap-2 rounded-lg border border-white/10 bg-white/5 px-3 py-1.5 text-left text-xs transition-colors hover:bg-white/10"
                      >
                        <div className="min-w-0">
                          {item.note ? (
                            <span className="mr-1.5 font-semibold text-sky-300">{item.note}:</span>
                          ) : null}
                          <span className="caption-text-selectable text-slate-200">{item.text}</span>
                          {item.pos ? (
                            <span className="ml-1.5 text-[10px] text-slate-400">({item.pos})</span>
                          ) : null}
                        </div>
                        <span className="shrink-0 text-slate-500 group-hover:text-slate-300">
                          {copiedKey === key ? (
                            <Check className="h-3 w-3 text-emerald-400" />
                          ) : (
                            <Copy className="h-3 w-3" />
                          )}
                        </span>
                      </button>
                    );
                  })}
                </div>
              </div>
            ) : null}

            {result.warning ? (
              <div className="rounded-lg border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-xs text-amber-200">
                {result.warning}
              </div>
            ) : null}

            {result.suggestions.length > 0 ? (
              <div className="flex flex-col gap-1.5">
                <div className="text-[11px] font-semibold tracking-wider text-slate-400 uppercase">
                  Sugerencias cercanas
                </div>
                <div className="flex flex-wrap gap-1.5">
                  {result.suggestions.map((sug) => (
                    <button
                      key={sug}
                      type="button"
                      onClick={() => {
                        setQueryText(sug);
                        void runTranslate(sug, sourceLang, targetLang, provider);
                      }}
                      className="rounded-md border border-white/15 bg-white/5 px-2.5 py-1 text-xs text-slate-200 hover:bg-white/10"
                    >
                      {sug}
                    </button>
                  ))}
                </div>
              </div>
            ) : null}
          </div>
        ) : null}
      </div>
    </div>
  );
}
