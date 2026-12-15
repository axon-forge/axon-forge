import React, { useState, useEffect, useCallback } from 'react';
import {
  Palette,
  Type,
  Sparkles,
  Check,
  RefreshCw,
  RotateCcw,
  X,
  Loader2,
  Database,
  ShieldCheck,
  Zap,
  Trash2,
  MessageSquare,
  Lock,
  Send,
  SlidersHorizontal,
} from 'lucide-react';
import { useI18n } from '../i18n/I18nContext';

export default function VariantStudioPanel({
  projectId,
  onClose,
  onApplied,
  isClientMode = false,
}) {
  const { t } = useI18n();
  const [activeTab, setActiveTab] = useState('copy'); // 'copy' | 'palette' | 'layout' | 'qa'
  const [state, setState] = useState(null);
  const [loading, setLoading] = useState(true);
  const [applyingId, setApplyingId] = useState(null);
  const [feedback, setFeedback] = useState(null);
  const [qaMessages, setQaMessages] = useState([]);
  const [qaInput, setQaInput] = useState('');
  const [qaBusy, setQaBusy] = useState(false);
  const [customStyleName, setCustomStyleName] = useState('');
  const [customDirective, setCustomDirective] = useState('');

  const loadState = useCallback(async () => {
    if (!projectId || !window.electronAPI?.variants?.getState) {
      setLoading(false);
      return;
    }
    try {
      setLoading(true);
      const res = await window.electronAPI.variants.getState(projectId);
      setState(res);
    } catch (err) {
      setFeedback({ type: 'error', text: String(err) });
    } finally {
      setLoading(false);
    }
  }, [projectId]);

  useEffect(() => {
    loadState();
  }, [loadState]);

  const handleApplyTone = async (tone, forceRegen = false) => {
    if (!projectId || applyingId) return;
    setApplyingId(tone.id);
    setFeedback(null);
    try {
      const res = await window.electronAPI.variants.applyCopyTone(
        projectId,
        tone.id,
        forceRegen
      );
      setFeedback({
        type: 'success',
        text: res?.fromCache
          ? t('variantStudio.appliedCached', { label: tone.name, ms: res.latencyMs ?? 1 })
          : t('variantStudio.generatedAndCached', { label: tone.name, count: res?.slotsUpdated ?? 0 }),
      });
      await loadState();
      if (onApplied) onApplied(res);
    } catch (err) {
      setFeedback({ type: 'error', text: String(err) });
    } finally {
      setApplyingId(null);
    }
  };

  const handleApplyPalette = async (paletteId, label) => {
    if (!projectId || applyingId) return;
    setApplyingId(paletteId);
    setFeedback(null);
    try {
      const res = await window.electronAPI.variants.applyPalette(projectId, paletteId);
      setFeedback({
        type: 'success',
        text: t('variantStudio.paletteApplied', { label, ms: res?.latencyMs ?? 1 }),
      });
      await loadState();
      if (onApplied) onApplied(res);
    } catch (err) {
      setFeedback({ type: 'error', text: String(err) });
    } finally {
      setApplyingId(null);
    }
  };

  const handleApplyTypography = async (presetId, label) => {
    if (!projectId || applyingId || !window.electronAPI?.variants?.applyTypography) return;
    setApplyingId(`typo:${presetId}`);
    setFeedback(null);
    try {
      const res = await window.electronAPI.variants.applyTypography(projectId, presetId);
      setFeedback({
        type: 'success',
        text: t('variantStudio.typographyApplied', { label, ms: res?.latencyMs ?? 1 }),
      });
      await loadState();
      if (onApplied) onApplied(res);
    } catch (err) {
      setFeedback({ type: 'error', text: String(err) });
    } finally {
      setApplyingId(null);
    }
  };

  const handleApplyDensity = async (presetId, label) => {
    if (!projectId || applyingId || !window.electronAPI?.variants?.applyDensity) return;
    setApplyingId(`dens:${presetId}`);
    setFeedback(null);
    try {
      const res = await window.electronAPI.variants.applyDensity(projectId, presetId);
      setFeedback({
        type: 'success',
        text: t('variantStudio.densityApplied', { label, ms: res?.latencyMs ?? 1 }),
      });
      await loadState();
      if (onApplied) onApplied(res);
    } catch (err) {
      setFeedback({ type: 'error', text: String(err) });
    } finally {
      setApplyingId(null);
    }
  };

  const handleClearCache = async () => {
    if (!projectId || !window.electronAPI?.variants?.clearProjectCache) return;
    try {
      await window.electronAPI.variants.clearProjectCache(projectId);
      setFeedback({ type: 'success', text: t('variantStudio.cacheCleared') });
      await loadState();
    } catch (err) {
      setFeedback({ type: 'error', text: String(err) });
    }
  };

  const handleQaSend = async (customMsg = null) => {
    if (!projectId || qaBusy || !window.electronAPI?.variants?.customQaTurn) return;
    const text = customMsg !== null ? customMsg : qaInput.trim();
    const nextMsgs = text ? [...qaMessages, { role: 'user', content: text }] : qaMessages;
    if (text) {
      setQaMessages(nextMsgs);
      setQaInput('');
    }
    setQaBusy(true);
    setFeedback(null);
    try {
      const res = await window.electronAPI.variants.customQaTurn(projectId, nextMsgs);
      setQaMessages((prev) => [...prev, { role: 'assistant', content: res.assistantMessage }]);
      if (res.suggestedStyleName) setCustomStyleName(res.suggestedStyleName);
      if (res.synthesizedDirective) setCustomDirective(res.synthesizedDirective);
    } catch (err) {
      setFeedback({ type: 'error', text: String(err) });
    } finally {
      setQaBusy(false);
    }
  };

  const handleGenerateCustomStyle = async () => {
    if (!projectId || applyingId || !window.electronAPI?.variants?.generateCustomStyle) return;
    if (!customStyleName.trim() || !customDirective.trim()) return;
    setApplyingId('custom_qa');
    setFeedback(null);
    try {
      const res = await window.electronAPI.variants.generateCustomStyle(
        projectId,
        customStyleName.trim(),
        customDirective.trim()
      );
      setFeedback({
        type: 'success',
        text: t('variantStudio.generatedAndCached', {
          label: customStyleName.trim(),
          count: res?.slotsUpdated ?? 0,
        }),
      });
      await loadState();
      setActiveTab('copy');
      if (onApplied) onApplied(res);
    } catch (err) {
      setFeedback({ type: 'error', text: String(err) });
    } finally {
      setApplyingId(null);
    }
  };

  const cacheKb = state?.cacheSizeBytes ? (state.cacheSizeBytes / 1024).toFixed(1) : '0.0';

  return (
    <div className="w-80 sm:w-96 bg-slate-900 border-l border-slate-800 flex flex-col h-full shrink-0 text-slate-100 shadow-2xl">
      {/* Header */}
      <div className="px-4 py-3 border-b border-slate-800 flex items-center justify-between bg-slate-900/95">
        <div className="flex items-center gap-2">
          <div className="w-7 h-7 rounded-lg bg-indigo-500/15 border border-indigo-500/30 flex items-center justify-center text-indigo-400">
            <Sparkles className="w-4 h-4" />
          </div>
          <div>
            <h3 className="text-xs font-bold text-white leading-tight">
              {t('variantStudio.title')}
            </h3>
            <p className="text-[10px] text-slate-400">
              {t('variantStudio.subtitle')}
            </p>
          </div>
        </div>
        <button
          onClick={onClose}
          className="p-1.5 rounded-lg text-slate-400 hover:text-white hover:bg-slate-800 transition-colors"
          title={t('common.close')}
        >
          <X className="w-4 h-4" />
        </button>
      </div>

      {/* Tabs */}
      <div className="px-3 pt-3 pb-2 border-b border-slate-800 flex items-center gap-1.5 bg-slate-950/40">
        <button
          onClick={() => setActiveTab('copy')}
          className={`flex-1 flex items-center justify-center gap-1 py-1.5 px-2 rounded-lg text-[11px] font-semibold transition-all ${
            activeTab === 'copy'
              ? 'bg-indigo-600 text-white shadow-sm'
              : 'bg-slate-800/60 text-slate-400 hover:text-slate-200'
          }`}
        >
          <Type className="w-3.5 h-3.5 shrink-0" />
          <span className="truncate">{t('variantStudio.tabCopy')}</span>
        </button>
        <button
          onClick={() => setActiveTab('palette')}
          className={`flex-1 flex items-center justify-center gap-1 py-1.5 px-2 rounded-lg text-[11px] font-semibold transition-all ${
            activeTab === 'palette'
              ? 'bg-indigo-600 text-white shadow-sm'
              : 'bg-slate-800/60 text-slate-400 hover:text-slate-200'
          }`}
        >
          <Palette className="w-3.5 h-3.5 shrink-0" />
          <span className="truncate">{t('variantStudio.tabColors')}</span>
        </button>
        <button
          onClick={() => setActiveTab('layout')}
          className={`flex-1 flex items-center justify-center gap-1 py-1.5 px-2 rounded-lg text-[11px] font-semibold transition-all ${
            activeTab === 'layout'
              ? 'bg-indigo-600 text-white shadow-sm'
              : 'bg-slate-800/60 text-slate-400 hover:text-slate-200'
          }`}
        >
          <SlidersHorizontal className="w-3.5 h-3.5 shrink-0" />
          <span className="truncate">{t('variantStudio.tabTypeDensity')}</span>
        </button>
        {!isClientMode && (
          <button
            onClick={() => setActiveTab('qa')}
            className={`flex-1 flex items-center justify-center gap-1 py-1.5 px-2 rounded-lg text-[11px] font-semibold transition-all ${
              activeTab === 'qa'
                ? 'bg-indigo-600 text-white shadow-sm'
                : 'bg-slate-800/60 text-slate-400 hover:text-slate-200'
            }`}
          >
            {state?.customQaEligible ? <MessageSquare className="w-3.5 h-3.5 shrink-0" /> : <Lock className="w-3.5 h-3.5 text-amber-400 shrink-0" />}
            <span className="truncate">{t('variantStudio.tabCustomQa')}</span>
          </button>
        )}
      </div>

      {/* Feedback Banner */}
      {feedback && (
        <div
          className={`mx-4 mt-3 px-3 py-2 rounded-lg text-[11px] font-medium border flex items-start justify-between gap-2 ${
            feedback.type === 'error'
              ? 'bg-rose-500/10 text-rose-300 border-rose-500/30'
              : 'bg-emerald-500/10 text-emerald-300 border-emerald-500/30'
          }`}
        >
          <span>{feedback.text}</span>
          <button onClick={() => setFeedback(null)} className="shrink-0 opacity-70 hover:opacity-100">
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      )}

      {/* Body */}
      <div className="flex-1 overflow-y-auto p-4 space-y-2.5">
        {loading ? (
          <div className="flex flex-col items-center justify-center py-12 text-slate-400 gap-2">
            <Loader2 className="w-5 h-5 animate-spin text-indigo-400" />
            <span className="text-xs">{t('common.loading')}</span>
          </div>
        ) : activeTab === 'copy' ? (
          <>
            <p className="text-[11px] text-slate-400 leading-relaxed mb-2">
              {t('variantStudio.copyHelp')}
            </p>
            {(state?.copyTones || []).map((tone) => {
              const isBusy = applyingId === tone.id;
              return (
                <div
                  key={tone.id}
                  className={`rounded-xl border p-3 transition-all ${
                    tone.isActive
                      ? 'bg-indigo-500/10 border-indigo-500/50 shadow-sm'
                      : 'bg-slate-950/60 border-slate-800 hover:border-slate-700'
                  }`}
                >
                  <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0">
                      <div className="flex items-center gap-1.5 flex-wrap">
                        <span className="text-xs font-bold text-white">{tone.name}</span>
                        {tone.recommended && (
                          <span className="text-[10px] font-semibold px-1.5 py-0.5 rounded-full bg-amber-500/15 text-amber-300 border border-amber-500/30">
                            {t('variantStudio.recommendedBadge')}
                          </span>
                        )}
                        {tone.cached && tone.id !== 'original' && (
                          <span className="inline-flex items-center gap-0.5 text-[10px] font-semibold px-1.5 py-0.5 rounded-full bg-emerald-500/10 text-emerald-300 border border-emerald-500/25">
                            <Zap className="w-2.5 h-2.5" />
                            {t('variantStudio.cachedInstant')}
                          </span>
                        )}
                      </div>
                      <p className="text-[11px] text-slate-400 mt-1 leading-snug">
                        {tone.tagline}
                      </p>
                    </div>
                  </div>

                  <div className="mt-2.5 flex items-center justify-between gap-2">
                    <span className="text-[10px] text-slate-500 font-mono">
                      {tone.slotCount} slots
                    </span>
                    <div className="flex items-center gap-1.5">
                      {tone.cached && tone.id !== 'original' && !isClientMode && (
                        <button
                          onClick={() => handleApplyTone(tone, true)}
                          disabled={!!applyingId}
                          className="p-1.5 rounded-lg border border-slate-700 text-slate-400 hover:text-white hover:bg-slate-800 disabled:opacity-40 transition-colors"
                          title={t('variantStudio.regenerateTooltip')}
                        >
                          <RefreshCw className="w-3 h-3" />
                        </button>
                      )}
                      <button
                        onClick={() => handleApplyTone(tone, false)}
                        disabled={!!applyingId || tone.isActive}
                        className={`px-2.5 py-1 rounded-lg text-[11px] font-semibold flex items-center gap-1 transition-all ${
                          tone.isActive
                            ? 'bg-emerald-500/20 text-emerald-300 border border-emerald-500/30 cursor-default'
                            : 'bg-indigo-600 hover:bg-indigo-500 text-white disabled:opacity-50'
                        }`}
                      >
                        {isBusy ? (
                          <>
                            <Loader2 className="w-3 h-3 animate-spin" />
                            <span>{tone.cached ? t('variantStudio.applying') : t('variantStudio.generating')}</span>
                          </>
                        ) : tone.isActive ? (
                          <>
                            <Check className="w-3 h-3" />
                            <span>{t('variantStudio.active')}</span>
                          </>
                        ) : tone.id === 'original' ? (
                          <>
                            <RotateCcw className="w-3 h-3" />
                            <span>{t('variantStudio.revert')}</span>
                          </>
                        ) : tone.cached ? (
                          <span>{t('variantStudio.switchInstant')}</span>
                        ) : (
                          <span>{t('variantStudio.generateAndApply')}</span>
                        )}
                      </button>
                    </div>
                  </div>
                </div>
              );
            })}
          </>
        ) : activeTab === 'palette' ? (
          <>
            <p className="text-[11px] text-slate-400 leading-relaxed mb-2">
              {t('variantStudio.paletteHelp')}
            </p>
            {!state?.canApplyPalette && (
              <div className="p-3 rounded-xl bg-amber-500/10 border border-amber-500/30 text-[11px] text-amber-200">
                {t('variantStudio.noStyleFile')}
              </div>
            )}

            {state?.activePaletteId && state.activePaletteId !== 'original' && (
              <button
                onClick={() => handleApplyPalette('original', t('variantStudio.originalTheme'))}
                disabled={!!applyingId}
                className="w-full py-2 px-3 rounded-xl border border-slate-700 bg-slate-800/70 hover:bg-slate-800 text-xs font-semibold text-slate-200 flex items-center justify-center gap-1.5 transition-colors"
              >
                <RotateCcw className="w-3.5 h-3.5" />
                <span>{t('variantStudio.restoreOriginalPalette')}</span>
              </button>
            )}

            {(state?.colorPalettes || []).map((pal) => {
              const isActive = state?.activePaletteId === pal.id;
              const isBusy = applyingId === pal.id;
              return (
                <div
                  key={pal.id}
                  className={`rounded-xl border p-3 transition-all ${
                    isActive
                      ? 'bg-indigo-500/10 border-indigo-500/50 shadow-sm'
                      : 'bg-slate-950/60 border-slate-800 hover:border-slate-700'
                  }`}
                >
                  <div className="flex items-start justify-between gap-2">
                    <div>
                      <div className="flex items-center gap-1.5 flex-wrap">
                        <span className="text-xs font-bold text-white">{pal.name}</span>
                        {pal.recommended && (
                          <span className="text-[10px] font-semibold px-1.5 py-0.5 rounded-full bg-amber-500/15 text-amber-300 border border-amber-500/30">
                            {t('variantStudio.recommendedBadge')}
                          </span>
                        )}
                      </div>
                      <p className="text-[11px] text-slate-400 mt-0.5">{pal.mood}</p>
                    </div>
                    <span
                      className="inline-flex items-center gap-1 text-[10px] font-mono px-1.5 py-0.5 rounded bg-emerald-500/10 text-emerald-300 border border-emerald-500/25 shrink-0"
                      title="WCAG 2.1 AA/AAA Contrast"
                    >
                      <ShieldCheck className="w-2.5 h-2.5" />
                      {pal.wcagFgRatio}:1
                    </span>
                  </div>

                  {/* Color Swatches */}
                  <div className="mt-2.5 flex items-center justify-between gap-2">
                    <div className="flex items-center gap-1.5">
                      {(pal.swatches || []).map((hex, idx) => (
                        <span
                          key={idx}
                          className="w-5 h-5 rounded-md border border-white/15 shadow-sm"
                          style={{ backgroundColor: hex }}
                          title={hex}
                        />
                      ))}
                    </div>

                    <button
                      onClick={() => handleApplyPalette(pal.id, pal.name)}
                      disabled={!!applyingId || !state?.canApplyPalette || isActive}
                      className={`px-2.5 py-1 rounded-lg text-[11px] font-semibold flex items-center gap-1 transition-all ${
                        isActive
                          ? 'bg-emerald-500/20 text-emerald-300 border border-emerald-500/30 cursor-default'
                          : 'bg-indigo-600 hover:bg-indigo-500 text-white disabled:opacity-40'
                      }`}
                    >
                      {isBusy ? (
                        <Loader2 className="w-3 h-3 animate-spin" />
                      ) : isActive ? (
                        <>
                          <Check className="w-3 h-3" />
                          <span>{t('variantStudio.active')}</span>
                        </>
                      ) : (
                        <span>{t('variantStudio.applyInstant')}</span>
                      )}
                    </button>
                  </div>
                </div>
              );
            })}
          </>
        ) : activeTab === 'layout' ? (
          <div className="space-y-4">
            <p className="text-[11px] text-slate-400 leading-relaxed">
              {t('variantStudio.typeDensityHelp')}
            </p>
            {!state?.canApplyPalette && (
              <div className="p-3 rounded-xl bg-amber-500/10 border border-amber-500/30 text-[11px] text-amber-200">
                {t('variantStudio.noStyleFile')}
              </div>
            )}

            {/* Typography Section */}
            <div className="space-y-2">
              <div className="flex items-center justify-between">
                <p className="text-[10px] font-bold uppercase tracking-wider text-slate-400">
                  {t('variantStudio.typographySection')}
                </p>
                {state?.activeTypographyId && state.activeTypographyId !== 'original' && (
                  <button
                    onClick={() => handleApplyTypography('original', t('variantStudio.originalTheme'))}
                    disabled={!!applyingId}
                    className="text-[10px] text-slate-400 hover:text-white flex items-center gap-1"
                  >
                    <RotateCcw className="w-3 h-3" />
                    <span>{t('variantStudio.revert')}</span>
                  </button>
                )}
              </div>

              {(state?.typographyPresets || []).map((tp) => {
                const isBusy = applyingId === `typo:${tp.id}`;
                return (
                  <div
                    key={tp.id}
                    className={`rounded-xl border p-3 transition-all ${
                      tp.isActive
                        ? 'bg-indigo-500/10 border-indigo-500/50 shadow-sm'
                        : 'bg-slate-950/60 border-slate-800 hover:border-slate-700'
                    }`}
                  >
                    <div className="flex items-start justify-between gap-2">
                      <div className="min-w-0">
                        <div className="flex items-center gap-1.5 flex-wrap">
                          <span className="text-xs font-bold text-white">{tp.name}</span>
                          {tp.recommended && (
                            <span className="text-[10px] font-semibold px-1.5 py-0.5 rounded-full bg-amber-500/15 text-amber-300 border border-amber-500/30">
                              {t('variantStudio.recommendedBadge')}
                            </span>
                          )}
                        </div>
                        <p className="text-[11px] text-slate-400 mt-0.5 leading-snug">{tp.tagline}</p>
                      </div>
                      <button
                        onClick={() => handleApplyTypography(tp.id, tp.name)}
                        disabled={!!applyingId || !state?.canApplyPalette || tp.isActive}
                        className={`px-2.5 py-1 rounded-lg text-[11px] font-semibold shrink-0 flex items-center gap-1 transition-all ${
                          tp.isActive
                            ? 'bg-emerald-500/20 text-emerald-300 border border-emerald-500/30 cursor-default'
                            : 'bg-indigo-600 hover:bg-indigo-500 text-white disabled:opacity-40'
                        }`}
                      >
                        {isBusy ? (
                          <Loader2 className="w-3 h-3 animate-spin" />
                        ) : tp.isActive ? (
                          <>
                            <Check className="w-3 h-3" />
                            <span>{t('variantStudio.active')}</span>
                          </>
                        ) : (
                          <span>{t('variantStudio.applyInstant')}</span>
                        )}
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>

            {/* Density Section */}
            <div className="space-y-2 pt-2 border-t border-slate-800">
              <div className="flex items-center justify-between">
                <p className="text-[10px] font-bold uppercase tracking-wider text-slate-400">
                  {t('variantStudio.densitySection')}
                </p>
                {state?.activeDensityId && state.activeDensityId !== 'original' && (
                  <button
                    onClick={() => handleApplyDensity('original', t('variantStudio.originalTheme'))}
                    disabled={!!applyingId}
                    className="text-[10px] text-slate-400 hover:text-white flex items-center gap-1"
                  >
                    <RotateCcw className="w-3 h-3" />
                    <span>{t('variantStudio.revert')}</span>
                  </button>
                )}
              </div>

              {(state?.densityPresets || []).map((dp) => {
                const isBusy = applyingId === `dens:${dp.id}`;
                return (
                  <div
                    key={dp.id}
                    className={`rounded-xl border p-3 transition-all ${
                      dp.isActive
                        ? 'bg-indigo-500/10 border-indigo-500/50 shadow-sm'
                        : 'bg-slate-950/60 border-slate-800 hover:border-slate-700'
                    }`}
                  >
                    <div className="flex items-start justify-between gap-2">
                      <div className="min-w-0">
                        <div className="flex items-center gap-1.5 flex-wrap">
                          <span className="text-xs font-bold text-white">{dp.name}</span>
                          {dp.recommended && (
                            <span className="text-[10px] font-semibold px-1.5 py-0.5 rounded-full bg-amber-500/15 text-amber-300 border border-amber-500/30">
                              {t('variantStudio.recommendedBadge')}
                            </span>
                          )}
                        </div>
                        <p className="text-[11px] text-slate-400 mt-0.5 leading-snug">{dp.tagline}</p>
                        <p className="text-[10px] font-mono text-slate-500 mt-1">
                          pad {dp.cardPadding} · gap {dp.sectionGap} · radius {dp.radiusBase}
                        </p>
                      </div>
                      <button
                        onClick={() => handleApplyDensity(dp.id, dp.name)}
                        disabled={!!applyingId || !state?.canApplyPalette || dp.isActive}
                        className={`px-2.5 py-1 rounded-lg text-[11px] font-semibold shrink-0 flex items-center gap-1 transition-all ${
                          dp.isActive
                            ? 'bg-emerald-500/20 text-emerald-300 border border-emerald-500/30 cursor-default'
                            : 'bg-indigo-600 hover:bg-indigo-500 text-white disabled:opacity-40'
                        }`}
                      >
                        {isBusy ? (
                          <Loader2 className="w-3 h-3 animate-spin" />
                        ) : dp.isActive ? (
                          <>
                            <Check className="w-3 h-3" />
                            <span>{t('variantStudio.active')}</span>
                          </>
                        ) : (
                          <span>{t('variantStudio.applyInstant')}</span>
                        )}
                      </button>
                    </div>
                  </div>
                );
              })}
            </div>
          </div>
        ) : (
          <div className="space-y-3">
            {!state?.customQaEligible ? (
              <div className="p-4 rounded-xl bg-amber-500/10 border border-amber-500/30 space-y-2">
                <div className="flex items-center gap-2 text-xs font-bold text-amber-300">
                  <Lock className="w-4 h-4 shrink-0" />
                  <span>{t('variantStudio.qaLockedTitle')}</span>
                </div>
                <p className="text-[11px] text-amber-100/90 leading-relaxed">
                  {state?.customQaHint}
                </p>
              </div>
            ) : (
              <>
                <p className="text-[11px] text-slate-400 leading-relaxed">
                  {t('variantStudio.qaHelp')}
                </p>

                {qaMessages.length === 0 ? (
                  <button
                    onClick={() => handleQaSend('')}
                    disabled={qaBusy}
                    className="w-full py-2.5 px-3 rounded-xl bg-indigo-600 hover:bg-indigo-500 text-white text-xs font-semibold flex items-center justify-center gap-2 transition-colors disabled:opacity-50"
                  >
                    {qaBusy ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <Sparkles className="w-3.5 h-3.5" />}
                    <span>{t('variantStudio.qaStartBtn')}</span>
                  </button>
                ) : (
                  <div className="space-y-2 max-h-56 overflow-y-auto pr-1">
                    {qaMessages.map((m, idx) => (
                      <div
                        key={idx}
                        className={`rounded-xl px-3 py-2 text-[11px] leading-relaxed whitespace-pre-wrap ${
                          m.role === 'user'
                            ? 'bg-indigo-600 text-white ml-6'
                            : 'bg-slate-950 border border-slate-800 text-slate-200 mr-4'
                        }`}
                      >
                        {m.content}
                      </div>
                    ))}
                    {qaBusy && (
                      <div className="flex items-center gap-2 text-[11px] text-slate-400">
                        <Loader2 className="w-3.5 h-3.5 animate-spin text-indigo-400" />
                        <span>{t('variantStudio.generating')}</span>
                      </div>
                    )}
                  </div>
                )}

                {qaMessages.length > 0 && (
                  <form
                    onSubmit={(e) => {
                      e.preventDefault();
                      handleQaSend();
                    }}
                    className="flex items-center gap-1.5"
                  >
                    <input
                      type="text"
                      value={qaInput}
                      onChange={(e) => setQaInput(e.target.value)}
                      placeholder={t('variantStudio.qaInputPlaceholder')}
                      disabled={qaBusy}
                      className="flex-1 bg-slate-950 border border-slate-700 focus:border-indigo-500 rounded-lg px-2.5 py-1.5 text-xs text-white placeholder-slate-500 focus:outline-none"
                    />
                    <button
                      type="submit"
                      disabled={qaBusy || !qaInput.trim()}
                      className="p-2 rounded-lg bg-indigo-600 hover:bg-indigo-500 disabled:opacity-40 text-white"
                    >
                      <Send className="w-3.5 h-3.5" />
                    </button>
                  </form>
                )}

                <div className="pt-2 border-t border-slate-800 space-y-2">
                  <input
                    type="text"
                    value={customStyleName}
                    onChange={(e) => setCustomStyleName(e.target.value)}
                    placeholder={t('variantStudio.qaNamePlaceholder')}
                    className="w-full bg-slate-950 border border-slate-800 rounded-lg px-2.5 py-1.5 text-xs text-white placeholder-slate-500 focus:outline-none focus:border-indigo-500"
                  />
                  <textarea
                    rows={3}
                    value={customDirective}
                    onChange={(e) => setCustomDirective(e.target.value)}
                    placeholder={t('variantStudio.qaDirectivePlaceholder')}
                    className="w-full bg-slate-950 border border-slate-800 rounded-lg px-2.5 py-1.5 text-[11px] text-slate-200 placeholder-slate-500 focus:outline-none focus:border-indigo-500 resize-none"
                  />
                  <button
                    onClick={handleGenerateCustomStyle}
                    disabled={!!applyingId || !customStyleName.trim() || !customDirective.trim()}
                    className="w-full py-2 px-3 rounded-xl bg-emerald-600 hover:bg-emerald-500 disabled:opacity-40 text-white text-xs font-semibold flex items-center justify-center gap-1.5 transition-colors"
                  >
                    {applyingId === 'custom_qa' ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <Sparkles className="w-3.5 h-3.5" />}
                    <span>{t('variantStudio.qaApplyBtn')}</span>
                  </button>
                </div>
              </>
            )}
          </div>
        )}
      </div>

      {/* Footer Cache Telemetry */}
      <div className="px-4 py-2.5 border-t border-slate-800 bg-slate-950/70 flex items-center justify-between text-[11px] text-slate-400">
        <div className="flex items-center gap-1.5" title="Stored outside client repository in compressed .axvc format">
          <Database className="w-3.5 h-3.5 text-indigo-400" />
          <span>{t('variantStudio.cacheFooter', { kb: cacheKb, count: state?.cachedTonesCount ?? 0 })}</span>
        </div>
        {!isClientMode && (
          <button
            onClick={handleClearCache}
            className="text-slate-500 hover:text-rose-400 flex items-center gap-1 transition-colors"
            title={t('variantStudio.clearCache')}
          >
            <Trash2 className="w-3 h-3" />
          </button>
        )}
      </div>
    </div>
  );
}
