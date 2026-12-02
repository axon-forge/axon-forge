import React, { useState, useEffect, useCallback } from 'react';
import {
  X, Activity, CheckCircle2, AlertTriangle, XCircle, Loader2,
  Play, Wrench, Cpu, RefreshCw, ShieldAlert, ChevronDown, ChevronRight
} from 'lucide-react';

const STATUS_BADGE = {
  passed: 'bg-emerald-500/15 text-emerald-300 border-emerald-500/30',
  warning: 'bg-amber-500/15 text-amber-300 border-amber-500/30',
  failed: 'bg-rose-500/15 text-rose-300 border-rose-500/30',
  skipped: 'bg-slate-700/40 text-slate-400 border-slate-600/40',
};

const TIER_LABEL = {
  small: 'Small Model (<=8B · Surgical Triage)',
  medium: 'Medium Model (14B · Balanced Triage)',
  large: 'Large Model (32B+ · Full Cross-File)',
};

export default function GeneralTestsModal({
  isOpen,
  onClose,
  projectId,
  recentLogs = [],
  onRecoveryComplete,
}) {
  const [report, setReport] = useState(null);
  const [loading, setLoading] = useState(false);
  const [recovering, setRecovering] = useState(false);
  const [recoveryResult, setRecoveryResult] = useState(null);
  const [error, setError] = useState('');
  const [includeAi, setIncludeAi] = useState(true);
  const [expandedIds, setExpandedIds] = useState({});

  const runDiagnostics = useCallback(async () => {
    if (!projectId) return;
    setLoading(true);
    setError('');
    try {
      const res = await window.electronAPI.diagnostics.runGeneralTests(
        projectId,
        null,
        recentLogs,
        includeAi
      );
      setReport(res);
    } catch (e) {
      setError(String(e?.message || e || 'Failed to run diagnostics'));
    } finally {
      setLoading(false);
    }
  }, [projectId, recentLogs, includeAi]);

  useEffect(() => {
    if (isOpen) {
      setRecoveryResult(null);
      runDiagnostics();
    }
  }, [isOpen]);

  const handleAutoRecover = async () => {
    if (!projectId || recovering) return;
    setRecovering(true);
    setError('');
    try {
      const res = await window.electronAPI.diagnostics.applyRecovery(
        projectId,
        null,
        null,
        recentLogs
      );
      setRecoveryResult(res);
      if (res?.updatedReport) {
        setReport(res.updatedReport);
      }
      if (onRecoveryComplete) {
        await onRecoveryComplete(res?.fixedFiles || []);
      }
    } catch (e) {
      setError(String(e?.message || e || 'Auto-recovery failed'));
    } finally {
      setRecovering(false);
    }
  };

  const toggleExpand = (id) => {
    setExpandedIds((prev) => ({ ...prev, [id]: !prev[id] }));
  };

  if (!isOpen) return null;

  const hasActionableIssues =
    report &&
    (report.overallStatus !== 'healthy' ||
      (report.bugLoops && report.bugLoops.length > 0) ||
      report.tscErrorCount > 0);

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 backdrop-blur-sm p-4">
      <div className="w-full max-w-4xl max-h-[88vh] flex flex-col rounded-2xl bg-slate-900 border border-slate-700/70 shadow-2xl text-slate-100 overflow-hidden">
        {/* Header */}
        <div className="flex items-center justify-between px-6 py-4 border-b border-slate-800 bg-slate-900/95 shrink-0">
          <div className="flex items-center gap-3">
            <div className="w-9 h-9 rounded-xl bg-indigo-500/15 border border-indigo-500/30 flex items-center justify-center text-indigo-400">
              <Activity className="w-5 h-5" />
            </div>
            <div>
              <h2 className="text-base font-bold text-white">General Tests &amp; Bug-Loop Diagnostics</h2>
              <p className="text-xs text-slate-400">
                Predefined health checks + Katastar &amp; Heal-Ledger loop breaker
              </p>
            </div>
          </div>
          <button
            onClick={onClose}
            className="p-2 rounded-lg text-slate-400 hover:text-white hover:bg-slate-800 transition-colors"
            title="Close"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Control Bar */}
        <div className="flex flex-wrap items-center justify-between gap-3 px-6 py-3 bg-slate-950/60 border-b border-slate-800 shrink-0">
          <div className="flex items-center gap-3 flex-wrap">
            {report?.adaptation && (
              <div className="inline-flex items-center gap-2 px-3 py-1 rounded-lg bg-slate-800/80 border border-slate-700 text-xs">
                <Cpu className="w-3.5 h-3.5 text-indigo-400" />
                <span className="font-semibold text-white">{report.adaptation.modelId}</span>
                <span className="text-slate-400">·</span>
                <span className="text-indigo-300">
                  {TIER_LABEL[report.adaptation.paramTier] || report.adaptation.paramTier}
                </span>
                <span className="text-slate-500 font-mono">ctx={report.adaptation.numCtx}</span>
              </div>
            )}
            <label className="flex items-center gap-2 text-xs text-slate-300 cursor-pointer select-none">
              <input
                type="checkbox"
                checked={includeAi}
                onChange={(e) => setIncludeAi(e.target.checked)}
                className="w-3.5 h-3.5 rounded border-slate-600 bg-slate-800 text-indigo-500"
              />
              Include Local AI Diagnosis
            </label>
          </div>

          <div className="flex items-center gap-2">
            <button
              onClick={runDiagnostics}
              disabled={loading || recovering}
              className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-semibold rounded-lg bg-slate-800 hover:bg-slate-700 text-slate-200 border border-slate-700 disabled:opacity-50"
            >
              {loading ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <RefreshCw className="w-3.5 h-3.5" />}
              Re-run Tests
            </button>
            <button
              onClick={handleAutoRecover}
              disabled={loading || recovering || !hasActionableIssues}
              className="inline-flex items-center gap-1.5 px-3.5 py-1.5 text-xs font-bold rounded-lg bg-indigo-600 hover:bg-indigo-500 text-white disabled:opacity-40 shadow-sm"
            >
              {recovering ? (
                <><Loader2 className="w-3.5 h-3.5 animate-spin" /> Running Loop-Break Recovery...</>
              ) : (
                <><Wrench className="w-3.5 h-3.5" /> Run Auto-Recovery &amp; Restart Server</>
              )}
            </button>
          </div>
        </div>

        {/* Body */}
        <div className="flex-1 overflow-y-auto px-6 py-4 space-y-5">
          {error && (
            <div className="p-3 rounded-xl bg-rose-500/10 border border-rose-500/30 text-rose-300 text-xs">
              {error}
            </div>
          )}

          {recoveryResult && (
            <div className="p-4 rounded-xl bg-emerald-500/10 border border-emerald-500/30 space-y-1.5">
              <div className="text-xs font-bold text-emerald-300">
                Recovery Complete — TSC Errors: {recoveryResult.beforeTscErrors} → {recoveryResult.afterTscErrors}
              </div>
              <p className="text-xs text-slate-300">{recoveryResult.summary}</p>
            </div>
          )}

          {loading && !report ? (
            <div className="py-12 flex flex-col items-center justify-center gap-3 text-slate-400">
              <Loader2 className="w-7 h-7 animate-spin text-indigo-400" />
              <p className="text-sm">Running predefined diagnostics, Katastar lookup &amp; AST checks...</p>
            </div>
          ) : report ? (
            <>
              {/* Overall & Katastar Summary */}
              <div className="grid grid-cols-2 sm:grid-cols-4 gap-3">
                <div className="p-3 rounded-xl bg-slate-950/70 border border-slate-800">
                  <div className="text-[11px] uppercase text-slate-500">Overall Health</div>
                  <div className={`text-sm font-bold mt-0.5 ${
                    report.overallStatus === 'healthy' ? 'text-emerald-400'
                      : report.overallStatus === 'warnings' ? 'text-amber-400' : 'text-rose-400'
                  }`}>
                    {report.overallStatus.toUpperCase()}
                  </div>
                </div>
                <div className="p-3 rounded-xl bg-slate-950/70 border border-slate-800">
                  <div className="text-[11px] uppercase text-slate-500">TypeScript Errors</div>
                  <div className="text-sm font-bold text-white mt-0.5">{report.tscErrorCount}</div>
                </div>
                <div className="p-3 rounded-xl bg-slate-950/70 border border-slate-800">
                  <div className="text-[11px] uppercase text-slate-500">Detected Bug Loops</div>
                  <div className={`text-sm font-bold mt-0.5 ${report.bugLoops.length > 0 ? 'text-amber-400' : 'text-emerald-400'}`}>
                    {report.bugLoops.length}
                  </div>
                </div>
                <div className="p-3 rounded-xl bg-slate-950/70 border border-slate-800">
                  <div className="text-[11px] uppercase text-slate-500">Katastar Store</div>
                  <div className="text-xs font-semibold text-slate-200 mt-1">
                    {report.katastarStats.verifiedEntries} verified · {report.katastarStats.disabledEntries} blocked
                  </div>
                </div>
              </div>

              {/* Bug-Loop Alerts */}
              {report.bugLoops.length > 0 && (
                <div className="space-y-2">
                  <h3 className="text-xs font-bold uppercase tracking-wider text-amber-400 flex items-center gap-1.5">
                    <ShieldAlert className="w-4 h-4" /> Stuck Bug Loops Detected
                  </h3>
                  {report.bugLoops.map((loop) => (
                    <div key={loop.filePath} className="p-3.5 rounded-xl bg-amber-500/10 border border-amber-500/30 space-y-2">
                      <div className="flex items-center justify-between gap-2">
                        <span className="text-xs font-bold text-amber-200 font-mono">{loop.filePath}</span>
                        <span className="text-[11px] px-2 py-0.5 rounded-full bg-amber-500/20 text-amber-300 font-semibold">
                          {loop.attempts} attempts
                        </span>
                      </div>
                      <p className="text-xs text-slate-300">{loop.reason}</p>
                      {loop.unresolvedErrors.length > 0 && (
                        <ul className="text-[11px] font-mono text-rose-300 space-y-0.5 bg-slate-950/60 p-2 rounded-lg">
                          {loop.unresolvedErrors.map((err, idx) => (
                            <li key={idx} className="truncate">{err}</li>
                          ))}
                        </ul>
                      )}
                      {loop.verifiedHints.length > 0 && (
                        <div className="text-[11px] text-emerald-300">
                          Katastar Hints: {loop.verifiedHints.join(' · ')}
                        </div>
                      )}
                      {loop.suppressedKatastarIds.length > 0 && (
                        <div className="text-[11px] text-slate-400">
                          Suppressed failed patches: {loop.suppressedKatastarIds.join(', ')}
                        </div>
                      )}
                    </div>
                  ))}
                </div>
              )}

              {/* Predefined Checks */}
              <div className="space-y-2">
                <h3 className="text-xs font-bold uppercase tracking-wider text-slate-400">Predefined General Tests</h3>
                <div className="space-y-2">
                  {report.checks.map((chk) => {
                    const expanded = !!expandedIds[chk.id];
                    const hasDetails = chk.details && chk.details.length > 0;
                    return (
                      <div key={chk.id} className="rounded-xl bg-slate-950/60 border border-slate-800 overflow-hidden">
                        <button
                          type="button"
                          onClick={() => hasDetails && toggleExpand(chk.id)}
                          className="w-full flex items-center justify-between gap-3 px-4 py-2.5 text-left hover:bg-slate-800/30"
                        >
                          <div className="flex items-center gap-2.5 min-w-0">
                            {chk.status === 'passed' ? (
                              <CheckCircle2 className="w-4 h-4 text-emerald-400 shrink-0" />
                            ) : chk.status === 'warning' ? (
                              <AlertTriangle className="w-4 h-4 text-amber-400 shrink-0" />
                            ) : chk.status === 'failed' ? (
                              <XCircle className="w-4 h-4 text-rose-400 shrink-0" />
                            ) : (
                              <Play className="w-4 h-4 text-slate-500 shrink-0" />
                            )}
                            <div className="min-w-0">
                              <div className="text-xs font-semibold text-white">{chk.title}</div>
                              <div className="text-[11px] text-slate-400 truncate">{chk.summary}</div>
                            </div>
                          </div>
                          <div className="flex items-center gap-2 shrink-0">
                            <span className={`text-[10px] font-bold uppercase px-2 py-0.5 rounded-full border ${STATUS_BADGE[chk.status] || STATUS_BADGE.skipped}`}>
                              {chk.status}
                            </span>
                            {hasDetails && (
                              expanded ? <ChevronDown className="w-3.5 h-3.5 text-slate-400" /> : <ChevronRight className="w-3.5 h-3.5 text-slate-400" />
                            )}
                          </div>
                        </button>
                        {hasDetails && expanded && (
                          <div className="px-4 pb-3 pt-1 border-t border-slate-800/80 bg-slate-950/80">
                            <ul className="space-y-1 text-[11px] font-mono text-slate-300">
                              {chk.details.map((line, i) => (
                                <li key={i} className="break-all">{line}</li>
                              ))}
                            </ul>
                          </div>
                        )}
                      </div>
                    );
                  })}
                </div>
              </div>

              {/* AI Diagnosis */}
              {report.aiDiagnosis && (
                <div className="p-4 rounded-xl bg-indigo-950/40 border border-indigo-500/30 space-y-1.5">
                  <div className="text-xs font-bold text-indigo-300">
                    Local AI Diagnosis ({report.adaptation.modelId})
                  </div>
                  <div className="text-xs text-slate-200 whitespace-pre-wrap leading-relaxed">
                    {report.aiDiagnosis}
                  </div>
                </div>
              )}

              {/* Structured Recovery Plan */}
              {report.recoveryPlan.length > 0 && (
                <div className="space-y-2">
                  <h3 className="text-xs font-bold uppercase tracking-wider text-slate-400">
                    Recovery Plan ({report.recoveryPlan.length} steps)
                  </h3>
                  <div className="space-y-2">
                    {report.recoveryPlan.map((step, idx) => (
                      <div key={step.stepId} className="p-3 rounded-xl bg-slate-950/60 border border-slate-800 flex items-start gap-3">
                        <span className="w-5 h-5 rounded-full bg-indigo-500/20 text-indigo-300 text-[11px] font-bold flex items-center justify-center shrink-0 mt-0.5">
                          {idx + 1}
                        </span>
                        <div className="min-w-0 flex-1 space-y-0.5">
                          <div className="text-xs font-semibold text-white">{step.title}</div>
                          <div className="text-[11px] text-slate-400">{step.rationale}</div>
                          {step.promptHint && (
                            <div className="text-[11px] text-indigo-300 font-mono truncate">{step.promptHint}</div>
                          )}
                        </div>
                      </div>
                    ))}
                  </div>
                </div>
              )}
            </>
          ) : null}
        </div>
      </div>
    </div>
  );
}
