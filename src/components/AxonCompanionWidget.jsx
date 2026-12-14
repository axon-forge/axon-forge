import React, { useState, useEffect, useRef } from 'react';
import { useLocation, useNavigate } from 'react-router-dom';
import {
  Bot,
  X,
  Send,
  Sparkles,
  AlertTriangle,
  Info,
  Loader2,
  Cpu,
  ArrowRight,
  Trash2,
} from 'lucide-react';
import { useI18n } from '../i18n/I18nContext';

export default function AxonCompanionWidget() {
  const { t } = useI18n();
  const location = useLocation();
  const navigate = useNavigate();
  const [open, setOpen] = useState(false);
  const [status, setStatus] = useState(null);
  const [messages, setMessages] = useState([]);
  const [input, setInput] = useState('');
  const [sending, setSending] = useState(false);
  const scrollRef = useRef(null);

  const loadStatus = async () => {
    try {
      if (window.electronAPI?.companion?.getStatus) {
        const res = await window.electronAPI.companion.getStatus(location.pathname);
        setStatus(res);
      }
    } catch {}
  };

  useEffect(() => {
    loadStatus();
  }, [location.pathname, open]);

  useEffect(() => {
    if (scrollRef.current) {
      scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
    }
  }, [messages, open]);

  const sendMessage = async (textOverride = null) => {
    const text = (textOverride ?? input).trim();
    if (!text || sending || !window.electronAPI?.companion?.chat) return;

    const nextMsgs = [...messages, { role: 'user', content: text }];
    setMessages(nextMsgs);
    if (!textOverride) setInput('');
    setSending(true);

    try {
      const res = await window.electronAPI.companion.chat(nextMsgs, {
        route: location.pathname,
      });
      setMessages((prev) => [
        ...prev,
        {
          role: 'assistant',
          content: res.message,
          modelUsed: res.modelUsed,
        },
      ]);
      if (res.proactiveHints) {
        setStatus((prev) => (prev ? { ...prev, proactiveHints: res.proactiveHints } : prev));
      }
    } catch (err) {
      setMessages((prev) => [
        ...prev,
        { role: 'assistant', content: `Error: ${String(err)}`, isError: true },
      ]);
    } finally {
      setSending(false);
    }
  };

  const hintCount = status?.proactiveHints?.length || 0;
  const hasWarningHint = status?.proactiveHints?.some((h) => h.severity === 'warning');
  const tier = status?.reasoningTier || 'standard';

  const tierBadgeClass =
    tier === 'workstation'
      ? 'bg-rose-500/15 text-rose-300 border-rose-500/30'
      : tier === 'pro'
      ? 'bg-indigo-500/15 text-indigo-300 border-indigo-500/30'
      : 'bg-slate-800 text-slate-300 border-slate-700';

  return (
    <div className="fixed bottom-5 right-5 z-40">
      {!open ? (
        <button
          onClick={() => setOpen(true)}
          className="flex items-center gap-2 px-3.5 py-2 rounded-full bg-slate-900/95 hover:bg-slate-800 border border-indigo-500/40 text-slate-100 shadow-2xl transition-all group"
          title={t('companion.openTooltip')}
        >
          <div className="w-6 h-6 rounded-full bg-indigo-600 flex items-center justify-center text-white shadow-sm">
            <Bot className="w-3.5 h-3.5" />
          </div>
          <span className="text-xs font-semibold">{t('companion.title')}</span>
          {hintCount > 0 && (
            <span
              className={`text-[10px] font-bold px-1.5 py-0.5 rounded-full ${
                hasWarningHint
                  ? 'bg-amber-500/20 text-amber-300 border border-amber-500/40'
                  : 'bg-indigo-500/20 text-indigo-300 border border-indigo-500/30'
              }`}
            >
              {hintCount}
            </span>
          )}
        </button>
      ) : (
        <div className="w-96 max-w-[92vw] h-[520px] max-h-[82vh] bg-slate-900 border border-slate-700/80 rounded-2xl shadow-2xl flex flex-col overflow-hidden text-slate-100">
          {/* Header */}
          <div className="px-4 py-3 border-b border-slate-800 bg-slate-950/70 flex items-center justify-between">
            <div className="flex items-center gap-2.5 min-w-0">
              <div className="w-8 h-8 rounded-xl bg-indigo-600/20 border border-indigo-500/30 flex items-center justify-center text-indigo-400 shrink-0">
                <Bot className="w-4 h-4" />
              </div>
              <div className="min-w-0">
                <div className="flex items-center gap-1.5">
                  <h3 className="text-xs font-bold text-white truncate">{t('companion.title')}</h3>
                  <span className={`text-[10px] font-mono px-1.5 py-0.5 rounded border ${tierBadgeClass}`}>
                    {tier}
                  </span>
                </div>
                <p className="text-[10px] text-slate-400 truncate font-mono">
                  {status?.activeModel || 'Ollama'} · {status?.ramGb ?? '?'} GB RAM
                </p>
              </div>
            </div>
            <div className="flex items-center gap-1">
              {messages.length > 0 && (
                <button
                  onClick={() => setMessages([])}
                  className="p-1.5 rounded-lg text-slate-500 hover:text-slate-200 hover:bg-slate-800 transition-colors"
                  title={t('companion.clearChat')}
                >
                  <Trash2 className="w-3.5 h-3.5" />
                </button>
              )}
              <button
                onClick={() => setOpen(false)}
                className="p-1.5 rounded-lg text-slate-400 hover:text-white hover:bg-slate-800 transition-colors"
              >
                <X className="w-4 h-4" />
              </button>
            </div>
          </div>

          {/* Body: Proactive Hints + Chat */}
          <div ref={scrollRef} className="flex-1 overflow-y-auto p-3.5 space-y-3">
            {hintCount > 0 && (
              <div className="space-y-1.5">
                <p className="text-[10px] font-bold uppercase tracking-wider text-slate-400 px-0.5">
                  {t('companion.observationsTitle')}
                </p>
                {status.proactiveHints.map((h) => (
                  <div
                    key={h.id}
                    className={`rounded-xl border p-2.5 text-[11px] ${
                      h.severity === 'warning'
                        ? 'bg-amber-500/10 border-amber-500/30 text-amber-100'
                        : h.severity === 'tip'
                        ? 'bg-indigo-500/10 border-indigo-500/30 text-indigo-100'
                        : 'bg-slate-950/70 border-slate-800 text-slate-200'
                    }`}
                  >
                    <div className="flex items-center justify-between gap-2 font-semibold">
                      <span className="flex items-center gap-1.5">
                        {h.severity === 'warning' ? (
                          <AlertTriangle className="w-3.5 h-3.5 text-amber-400 shrink-0" />
                        ) : h.severity === 'tip' ? (
                          <Sparkles className="w-3.5 h-3.5 text-indigo-400 shrink-0" />
                        ) : (
                          <Info className="w-3.5 h-3.5 text-sky-400 shrink-0" />
                        )}
                        {h.title}
                      </span>
                      {h.actionRoute && (
                        <button
                          onClick={() => {
                            navigate(h.actionRoute);
                            setOpen(false);
                          }}
                          className="text-[10px] px-1.5 py-0.5 rounded bg-slate-800 hover:bg-slate-700 text-white flex items-center gap-0.5 shrink-0"
                        >
                          <span>{t('companion.openAction')}</span>
                          <ArrowRight className="w-2.5 h-2.5" />
                        </button>
                      )}
                    </div>
                    <p className="text-[10px] opacity-85 mt-1 leading-relaxed">{h.detail}</p>
                  </div>
                ))}
              </div>
            )}

            {messages.length === 0 ? (
              <div className="bg-slate-950/60 border border-slate-800 rounded-xl p-3 space-y-2">
                <p className="text-[11px] text-slate-300 leading-relaxed">
                  {t('companion.welcome')}
                </p>
                <div className="flex flex-wrap gap-1.5">
                  {[
                    t('companion.quickModelCheck'),
                    t('companion.quickNextSteps'),
                    t('companion.quickLimitations'),
                  ].map((q, idx) => (
                    <button
                      key={idx}
                      onClick={() => sendMessage(q)}
                      disabled={sending}
                      className="text-[10px] px-2.5 py-1 rounded-lg bg-slate-800 hover:bg-indigo-600/30 border border-slate-700 hover:border-indigo-500/40 text-slate-200 transition-colors text-left"
                    >
                      {q}
                    </button>
                  ))}
                </div>
              </div>
            ) : (
              messages.map((m, idx) => (
                <div
                  key={idx}
                  className={`flex ${m.role === 'user' ? 'justify-end' : 'justify-start'}`}
                >
                  <div
                    className={`max-w-[85%] rounded-xl px-3 py-2 text-xs leading-relaxed whitespace-pre-wrap ${
                      m.role === 'user'
                        ? 'bg-indigo-600 text-white'
                        : m.isError
                        ? 'bg-rose-500/15 border border-rose-500/30 text-rose-200'
                        : 'bg-slate-950 border border-slate-800 text-slate-200'
                    }`}
                  >
                    {m.content}
                    {m.modelUsed && (
                      <div className="mt-1 pt-1 border-t border-slate-800/80 text-[9px] text-slate-500 font-mono flex items-center gap-1">
                        <Cpu className="w-2.5 h-2.5" />
                        <span>{m.modelUsed}</span>
                      </div>
                    )}
                  </div>
                </div>
              ))
            )}

            {sending && (
              <div className="flex items-center gap-2 text-xs text-slate-400 px-1">
                <Loader2 className="w-3.5 h-3.5 animate-spin text-indigo-400" />
                <span>{t('companion.thinking')}</span>
              </div>
            )}
          </div>

          {/* Input Bar */}
          <form
            onSubmit={(e) => {
              e.preventDefault();
              sendMessage();
            }}
            className="p-3 border-t border-slate-800 bg-slate-950/80 flex items-center gap-2"
          >
            <input
              type="text"
              value={input}
              onChange={(e) => setInput(e.target.value)}
              placeholder={t('companion.inputPlaceholder')}
              disabled={sending}
              className="flex-1 bg-slate-900 border border-slate-700 focus:border-indigo-500 rounded-xl px-3 py-2 text-xs text-white placeholder-slate-500 focus:outline-none"
            />
            <button
              type="submit"
              disabled={sending || !input.trim()}
              className="p-2 rounded-xl bg-indigo-600 hover:bg-indigo-500 disabled:opacity-40 text-white transition-colors"
            >
              <Send className="w-3.5 h-3.5" />
            </button>
          </form>
        </div>
      )}
    </div>
  );
}
