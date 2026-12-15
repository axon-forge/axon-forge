import React, { useState, useEffect, useRef } from 'react';
import {
  Activity,
  Cpu,
  HardDrive,
  AlertTriangle,
  Battery,
  BatteryCharging,
  Sparkles,
  PauseCircle,
  X,
} from 'lucide-react';
import { useI18n } from '../i18n/I18nContext';

export default function ResourceGuardWidget() {
  const { t } = useI18n();
  const [snap, setSnap] = useState(null);
  const [open, setOpen] = useState(false);
  const [saving, setSaving] = useState(false);
  const [quietNotice, setQuietNotice] = useState(null);
  const containerRef = useRef(null);

  const fetchSnapshot = async () => {
    try {
      if (window.electronAPI?.resourceGuard?.getSnapshot) {
        const res = await window.electronAPI.resourceGuard.getSnapshot();
        setSnap(res);
      }
    } catch {}
  };

  useEffect(() => {
    fetchSnapshot();
    const timer = setInterval(fetchSnapshot, 8000);
    let unsubNotice = null;
    if (window.electronAPI?.resourceGuard?.onNotice) {
      unsubNotice = window.electronAPI.resourceGuard.onNotice((payload) => {
        // Strict quiet-notifications rule: NEVER interrupt when app window is hidden or unfocused!
        const isActiveInApp =
          typeof document !== 'undefined' &&
          document.visibilityState === 'visible' &&
          document.hasFocus();
        if (payload?.quietOnlyWhenFocused !== false && !isActiveInApp) {
          return;
        }
        setQuietNotice(payload);
        setTimeout(() => {
          setQuietNotice((cur) => (cur === payload ? null : cur));
        }, 4500);
      });
    }
    return () => {
      clearInterval(timer);
      if (typeof unsubNotice === 'function') unsubNotice();
    };
  }, []);

  useEffect(() => {
    const onClickOutside = (e) => {
      if (containerRef.current && !containerRef.current.contains(e.target)) {
        setOpen(false);
      }
    };
    if (open) document.addEventListener('mousedown', onClickOutside);
    return () => document.removeEventListener('mousedown', onClickOutside);
  }, [open]);

  const updateIdleConfig = async (enabled, allowOnBattery, quietNotifications) => {
    if (!window.electronAPI?.resourceGuard?.setIdleConfig || saving) return;
    setSaving(true);
    try {
      const next = await window.electronAPI.resourceGuard.setIdleConfig(
        enabled,
        allowOnBattery,
        snap?.idleConfig?.maxCacheMb || 50,
        quietNotifications ?? snap?.idleConfig?.quietNotifications ?? true
      );
      setSnap(next);
    } finally {
      setSaving(false);
    }
  };

  const status = snap?.status || 'optimal';
  const badgeClasses =
    status === 'critical'
      ? 'bg-rose-500/10 border-rose-500/30 text-rose-300'
      : status === 'elevated'
      ? 'bg-amber-500/10 border-amber-500/30 text-amber-300'
      : 'bg-emerald-500/10 border-emerald-500/20 text-emerald-400';

  const dotClass =
    status === 'critical'
      ? 'bg-rose-500'
      : status === 'elevated'
      ? 'bg-amber-500'
      : 'bg-emerald-500';

  return (
    <div className="relative" ref={containerRef}>
      <button
        onClick={() => {
          setOpen((v) => !v);
          fetchSnapshot();
        }}
        className={`flex items-center gap-2 px-3 py-1.5 border rounded-full transition-colors ${badgeClasses}`}
        title={t('resourceGuard.toggleTooltip')}
      >
        <div className={`w-2 h-2 rounded-full ${dotClass} animate-pulse`} />
        <span className="text-xs font-medium">
          {snap
            ? `RAM ${snap.ramPct.toFixed(0)}% · CPU ${snap.cpuPct.toFixed(0)}%`
            : t('nav.systemReady')}
        </span>
        {snap?.suggestions?.length > 0 && (
          <AlertTriangle className="w-3.5 h-3.5 text-amber-400 shrink-0" />
        )}
      </button>

      {quietNotice && !open && (
        <div
          className={`absolute right-0 mt-2 w-72 px-3 py-2 rounded-xl border text-[11px] shadow-xl z-40 ${
            quietNotice.severity === 'warning'
              ? 'bg-amber-950/95 border-amber-500/40 text-amber-100'
              : 'bg-slate-900/95 border-indigo-500/40 text-slate-100'
          }`}
        >
          {quietNotice.message}
        </div>
      )}

      {open && snap && (
        <div className="absolute right-0 mt-2 w-96 max-w-[92vw] bg-slate-900 border border-slate-700/80 rounded-2xl shadow-2xl p-4 z-50 text-slate-100">
          {/* Header */}
          <div className="flex items-center justify-between pb-3 border-b border-slate-800">
            <div className="flex items-center gap-2">
              <Activity className="w-4 h-4 text-indigo-400" />
              <span className="text-xs font-bold uppercase tracking-wider text-slate-200">
                {t('resourceGuard.title')}
              </span>
            </div>
            <button
              onClick={() => setOpen(false)}
              className="p-1 text-slate-400 hover:text-white rounded"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>

          {/* Hardware Bars */}
          <div className="grid grid-cols-2 gap-2.5 mt-3">
            <div className="bg-slate-950/70 border border-slate-800 rounded-xl p-2.5">
              <div className="flex items-center justify-between text-[11px] text-slate-400">
                <span className="flex items-center gap-1"><HardDrive className="w-3 h-3" /> RAM</span>
                <span className="font-mono font-bold text-white">{snap.ramPct.toFixed(0)}%</span>
              </div>
              <div className="w-full h-1.5 bg-slate-800 rounded-full mt-1.5 overflow-hidden">
                <div
                  className={`h-full rounded-full ${
                    snap.ramPct >= 84 ? 'bg-rose-500' : snap.ramPct >= 72 ? 'bg-amber-500' : 'bg-emerald-500'
                  }`}
                  style={{ width: `${Math.min(100, snap.ramPct)}%` }}
                />
              </div>
              <p className="text-[10px] text-slate-500 mt-1 font-mono">
                {snap.ramUsedGb} / {snap.ramTotalGb} GB ({snap.ramFreeGb} GB free)
              </p>
            </div>

            <div className="bg-slate-950/70 border border-slate-800 rounded-xl p-2.5">
              <div className="flex items-center justify-between text-[11px] text-slate-400">
                <span className="flex items-center gap-1"><Cpu className="w-3 h-3" /> CPU</span>
                <span className="font-mono font-bold text-white">{snap.cpuPct.toFixed(0)}%</span>
              </div>
              <div className="w-full h-1.5 bg-slate-800 rounded-full mt-1.5 overflow-hidden">
                <div
                  className={`h-full rounded-full ${
                    snap.cpuPct >= 85 ? 'bg-rose-500' : snap.cpuPct >= 70 ? 'bg-amber-500' : 'bg-indigo-500'
                  }`}
                  style={{ width: `${Math.min(100, snap.cpuPct)}%` }}
                />
              </div>
              <p className="text-[10px] text-slate-500 mt-1 flex items-center gap-1">
                {snap.onBattery ? (
                  <>
                    <Battery className="w-3 h-3 text-amber-400" />
                    <span>{t('resourceGuard.batteryMode', { pct: snap.batteryPct ?? '?' })}</span>
                  </>
                ) : (
                  <>
                    <BatteryCharging className="w-3 h-3 text-emerald-400" />
                    <span>{t('resourceGuard.acPower')}</span>
                  </>
                )}
              </p>
            </div>
          </div>

          {snap.vramTotalMb && (
            <div className="mt-2 bg-slate-950/70 border border-slate-800 rounded-xl px-3 py-2 flex items-center justify-between text-[11px]">
              <span className="text-slate-400">GPU VRAM</span>
              <div className="flex items-center gap-2">
                <span className="font-mono text-slate-200 font-semibold">
                  {snap.vramUsedMb} / {snap.vramTotalMb} MB ({snap.vramPct?.toFixed(0)}%)
                </span>
                {typeof snap.gpuTempC === 'number' && (
                  <span
                    className={`font-mono px-1.5 py-0.5 rounded border text-[10px] font-bold ${
                      snap.gpuTempC >= 82
                        ? 'bg-rose-500/15 border-rose-500/40 text-rose-300'
                        : snap.gpuTempC >= 78
                        ? 'bg-amber-500/15 border-amber-500/40 text-amber-300'
                        : 'bg-slate-800 border-slate-700 text-slate-300'
                    }`}
                    title={t('resourceGuard.gpuTempTooltip')}
                  >
                    {snap.gpuTempC}°C
                  </span>
                )}
              </div>
            </div>
          )}

          {/* Suggestions when under pressure */}
          {snap.suggestions && snap.suggestions.length > 0 && (
            <div className="mt-3 p-2.5 rounded-xl bg-amber-500/10 border border-amber-500/30 space-y-1.5">
              <div className="flex items-center gap-1.5 text-[11px] font-bold text-amber-300">
                <AlertTriangle className="w-3.5 h-3.5 shrink-0" />
                <span>{t('resourceGuard.suggestionsTitle')}</span>
              </div>
              {snap.suggestions.map((msg, i) => (
                <p key={i} className="text-[11px] text-amber-100/90 leading-snug">
                  • {msg}
                </p>
              ))}
            </div>
          )}

          {/* Open Heavy Apps */}
          {snap.topOpenApps && snap.topOpenApps.length > 0 && (
            <div className="mt-3">
              <p className="text-[10px] font-bold uppercase tracking-wider text-slate-400 mb-1.5">
                {t('resourceGuard.openAppsTitle')}
              </p>
              <div className="space-y-1 max-h-32 overflow-y-auto pr-1">
                {snap.topOpenApps.map((app) => (
                  <div
                    key={app.processKey}
                    className="flex items-center justify-between text-[11px] px-2.5 py-1.5 rounded-lg bg-slate-950/60 border border-slate-800/80"
                    title={app.closeHint}
                  >
                    <div className="flex items-center gap-2 min-w-0">
                      <span className="font-medium text-slate-200 truncate">{app.name}</span>
                      <span className="text-[10px] text-slate-500 font-mono">
                        ({app.processCount})
                      </span>
                    </div>
                    <span className="font-mono text-[11px] text-slate-300 shrink-0">
                      {app.memoryMb} MB
                    </span>
                  </div>
                ))}
              </div>
            </div>
          )}

          {/* Opt-in Idle Variant Worker Controls */}
          <div className="mt-3 pt-3 border-t border-slate-800 space-y-2">
            <div className="flex items-start justify-between gap-3">
              <div>
                <div className="flex items-center gap-1.5 text-xs font-semibold text-white">
                  <Sparkles className="w-3.5 h-3.5 text-indigo-400" />
                  <span>{t('resourceGuard.idleWorkerLabel')}</span>
                </div>
                <p className="text-[10px] text-slate-400 mt-0.5 leading-snug">
                  {t('resourceGuard.idleWorkerDesc')}
                </p>
              </div>
              <button
                onClick={() =>
                  updateIdleConfig(!snap.idleConfig?.enabled, !!snap.idleConfig?.allowOnBattery)
                }
                disabled={saving}
                className={`px-2.5 py-1 rounded-lg text-[11px] font-bold shrink-0 transition-colors ${
                  snap.idleConfig?.enabled
                    ? 'bg-emerald-600 hover:bg-emerald-500 text-white'
                    : 'bg-slate-800 hover:bg-slate-700 text-slate-300 border border-slate-700'
                }`}
              >
                {snap.idleConfig?.enabled ? t('resourceGuard.on') : t('resourceGuard.off')}
              </button>
            </div>

            {snap.idleConfig?.enabled && (
              <div className="space-y-1.5 pt-1">
                <div className="flex items-center justify-between text-[11px] text-slate-400">
                  <label className="flex items-center gap-2 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={!!snap.idleConfig?.allowOnBattery}
                      onChange={(e) => updateIdleConfig(true, e.target.checked, snap.idleConfig?.quietNotifications)}
                      className="rounded border-slate-700 bg-slate-950 text-indigo-600"
                    />
                    <span>{t('resourceGuard.allowOnBattery')}</span>
                  </label>
                  <span className="text-[10px] font-mono text-indigo-300 flex items-center gap-1">
                    {!snap.idleSafeForBackgroundAi && <PauseCircle className="w-3 h-3 text-amber-400" />}
                    {snap.idleWorkerState}
                  </span>
                </div>
                <label className="flex items-center gap-2 cursor-pointer text-[11px] text-slate-400">
                  <input
                    type="checkbox"
                    checked={snap.idleConfig?.quietNotifications !== false}
                    onChange={(e) => updateIdleConfig(true, !!snap.idleConfig?.allowOnBattery, e.target.checked)}
                    className="rounded border-slate-700 bg-slate-950 text-indigo-600"
                  />
                  <span>{t('resourceGuard.quietNotifications')}</span>
                </label>
              </div>
            )}

            {snap.pauseReason && snap.idleConfig?.enabled && (
              <p className="text-[10px] text-amber-300/90 italic">{snap.pauseReason}</p>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
