/**
 * Axiom Forge - Floating Progress Window
 * Always-on-top draggable window for generation/deployment progress
 * Supports Play/Pause, Stop with confirmation modal, and Crash/Kill Recovery.
 */

import React, { useState, useEffect } from 'react';
import { 
  X, 
  Pause, 
  Play, 
  RotateCcw,
  CheckCircle2,
  AlertCircle,
  Loader2,
  ExternalLink,
  Minimize2,
  WifiOff
} from 'lucide-react';
import { useI18n, LanguageSelector } from '../i18n/I18nContext';

// Progress phase display (uses i18n keys)
const PHASE_DISPLAY = {
  'fetch-manifest': { key: 'floating.phaseFetchManifest', icon: Loader2 },
  'manifest-expansion': { key: 'floating.phaseExpanding', icon: Loader2 },
  'generate-files': { key: 'floating.phaseGenerating', icon: Loader2 },
  'install-deps': { key: 'floating.phaseInstalling', icon: Loader2 },
  'pull-model': { key: 'floating.phasePullingModel', icon: Loader2 },
  'save-project': { key: 'floating.phaseSaving', icon: Loader2 },
  'push-github': { key: 'floating.phasePushingGithub', icon: Loader2 },
  'deploy-vercel': { key: 'floating.phaseDeployingVercel', icon: Loader2 },
  'verify-deployment': { key: 'floating.phaseVerifying', icon: Loader2 },
  'paused': { key: 'floating.phasePaused', icon: Pause },
  'stopped': { key: 'floating.phaseStopped', icon: AlertCircle },
  'complete': { key: 'floating.phaseComplete', icon: CheckCircle2 },
  'error': { key: 'floating.phaseError', icon: AlertCircle }
};

function FloatingProgress() {
  const { t } = useI18n();
  const [isMinimized, setIsMinimized] = useState(false);
  const [showLogs, setShowLogs] = useState(false);
  const [showStopConfirm, setShowStopConfirm] = useState(false);
  const [isActionLoading, setIsActionLoading] = useState(false);
  
  const [progress, setProgress] = useState({
    phase: 'idle',
    status: 'idle',
    offlineWaiting: false,
    pausedReason: null,
    hasWarnings: false,
    warnings: [],
    message: 'Waiting to start...',
    progress: 0,
    projectId: null,
    taskId: null,
    urls: null,
    history: []
  });

  const [version, setVersion] = useState('v1.1.9');

  // Subscribe to task progress and synchronize initial state
  useEffect(() => {
    // Get real version
    window.electronAPI.app.getVersion().then(res => {
      if (res.success) setVersion(`v${res.version}`);
    });

    // 1. Parse projectId from URL search or hash query string
    const searchParams = new URLSearchParams(window.location.search);
    const hashQuery = window.location.hash.includes('?') ? window.location.hash.split('?')[1] : '';
    const hashParams = new URLSearchParams(hashQuery);
    const projectId = searchParams.get('projectId') || searchParams.get('id') || hashParams.get('projectId') || hashParams.get('id');

    if (projectId) {
      setProgress(prev => ({ ...prev, projectId }));
    }

    // 2. Initial sync - check if there's already an active task or checkpoint on disk
    const syncStatus = async () => {
      if (projectId) {
        try {
          const result = await window.electronAPI.task.getActiveTaskByProject(projectId);
          if (result.success && result.task) {
            const taskWarnings = Array.isArray(result.task.warnings) ? result.task.warnings : [];
            const taskHasWarnings = Boolean(result.task.hasWarnings || taskWarnings.length > 0);
            setProgress(prev => ({
              ...prev,
              ...result.task,
              projectId: projectId,
              phase: result.task.phase || prev.phase,
              status: result.task.status || prev.status,
              offlineWaiting: Boolean(result.task.offlineWaiting),
              pausedReason: result.task.pausedReason || null,
              hasWarnings: taskHasWarnings,
              warnings: taskWarnings,
              message: result.task.message || prev.message || 'Restoring session...',
              history: [...(prev.history || []), { time: Date.now(), msg: 'Synced with background task / checkpoint' }]
            }));
          }
        } catch (error) {
          console.error('[Floating] Sync failed:', error);
        }
      }
    };

    syncStatus();

    // 3. Listen for future updates
    const unsubscribe = window.electronAPI.task.onProgress((data) => {
      if (projectId && data.projectId && data.projectId !== projectId) return;
      setProgress(prev => {
        const nextPhase = data.phase || prev.phase;
        const nextStatus = data.status || data.phase || prev.status;
        const nextIsPaused = nextPhase === 'paused' || nextStatus === 'paused';
        const nextOfflineWaiting = data.offlineWaiting !== undefined
          ? Boolean(data.offlineWaiting)
          : (nextIsPaused ? Boolean(prev.offlineWaiting) : false);
        const nextPausedReason = data.pausedReason !== undefined
          ? data.pausedReason
          : (nextIsPaused ? (prev.pausedReason ?? null) : null);
        const nextWarnings = Array.isArray(data.warnings) ? data.warnings : (nextPhase === 'complete' ? (prev.warnings || []) : []);
        const nextHasWarnings = data.hasWarnings !== undefined
          ? Boolean(data.hasWarnings)
          : (nextPhase === 'complete' ? Boolean(prev.hasWarnings || nextWarnings.length > 0) : false);

        return {
          ...prev,
          ...data,
          projectId: data.projectId || prev.projectId || projectId,
          phase: nextPhase,
          status: nextStatus,
          offlineWaiting: nextOfflineWaiting,
          pausedReason: nextPausedReason,
          hasWarnings: nextHasWarnings,
          warnings: nextWarnings,
          message: data.message || prev.message,
          history: [...(prev.history || []), { time: Date.now(), msg: data.message }]
        };
      });
    });

    return () => unsubscribe();
  }, []);

  // Handle window controls
  const handleClose = () => {
    window.electronAPI.window.closeFloating();
  };

  // Play / Pause / Stop Handlers
  const handlePause = async () => {
    setIsActionLoading(true);
    try {
      const tId = progress.taskId || progress.projectId;
      if (tId) {
        await window.electronAPI.task.pause(tId);
        setProgress(p => ({
          ...p,
          phase: 'paused',
          status: 'paused',
          offlineWaiting: false,
          pausedReason: null,
          message: t('floating.msgPaused')
        }));
      }
    } catch (err) {
      console.error('Failed to pause:', err);
    } finally {
      setIsActionLoading(false);
    }
  };

  const handleResume = async () => {
    setIsActionLoading(true);
    try {
      if ((progress.offlineWaiting || !progress.taskId) && progress.projectId) {
        setProgress(p => ({
          ...p,
          phase: 'install-deps',
          status: 'generating',
          offlineWaiting: false,
          pausedReason: null,
          message: t('floating.msgResumingDeps')
        }));
        await window.electronAPI.task.resumeGeneration(progress.projectId);
        return;
      }

      const tId = progress.taskId || progress.projectId;
      if (tId) {
        try {
          await window.electronAPI.task.resume(tId);
        } catch (resumeErr) {
          if (progress.projectId) {
            await window.electronAPI.task.resumeGeneration(progress.projectId);
          } else {
            throw resumeErr;
          }
        }
        setProgress(p => ({
          ...p,
          phase: 'generate-files',
          status: 'generating',
          offlineWaiting: false,
          pausedReason: null,
          message: t('floating.msgResumingGen')
        }));
      }
    } catch (err) {
      console.error('Failed to resume:', err);
    } finally {
      setIsActionLoading(false);
    }
  };

  const handleRequestStop = () => {
    setShowStopConfirm(true);
  };

  const handleConfirmStop = async () => {
    setShowStopConfirm(false);
    setIsActionLoading(true);
    try {
      const tId = progress.projectId || progress.taskId;
      if (tId) {
        await window.electronAPI.task.stop(tId);
        setProgress(p => ({
          ...p,
          phase: 'stopped',
          status: 'stopped',
          offlineWaiting: false,
          pausedReason: null,
          message: t('floating.msgStoppedDisk')
        }));
      }
    } catch (err) {
      console.error('Failed to stop task:', err);
    } finally {
      setIsActionLoading(false);
    }
  };

  const handleResumeInterrupted = async () => {
    setIsActionLoading(true);
    try {
      if (progress.projectId) {
        setProgress(p => ({
          ...p,
          phase: 'generate-files',
          status: 'generating',
          offlineWaiting: false,
          pausedReason: null,
          message: t('floating.msgLoadingCheckpoint')
        }));
        await window.electronAPI.task.resumeGeneration(progress.projectId);
      }
    } catch (err) {
      console.error('Failed to resume generation:', err);
      setProgress(p => ({ ...p, phase: 'error', error: err.message || String(err) }));
    } finally {
      setIsActionLoading(false);
    }
  };

  const handleRestart = () => {
    if (progress.projectId) {
      window.electronAPI.task.startGeneration(progress.projectId);
    }
  };

  const isPaused = progress.phase === 'paused' || progress.status === 'paused';
  const isOfflineWaiting = Boolean(isPaused && progress.offlineWaiting);
  const isStopped = progress.phase === 'stopped' || progress.status === 'stopped';
  const isComplete = progress.phase === 'complete';
  const isError = progress.phase === 'error';
  const isRunning = !isComplete && !isError && !isStopped;
  const warningsList = Array.isArray(progress.warnings) ? progress.warnings : [];
  const hasWarnings = Boolean(progress.hasWarnings || warningsList.length > 0);
  const isCompleteWarn = isComplete && hasWarnings;

  const phaseInfo = PHASE_DISPLAY[progress.phase] || PHASE_DISPLAY['fetch-manifest'];
  const phaseLabel = t(phaseInfo.key);
  const PhaseIcon = isOfflineWaiting ? WifiOff : isCompleteWarn ? AlertCircle : phaseInfo.icon;

  if (isMinimized) {
    return (
      <div 
        className="window-drag bg-slate-900/95 backdrop-blur-xl border border-slate-700 rounded-xl shadow-2xl overflow-hidden"
        style={{ width: '220px' }}
      >
        <div className="flex items-center justify-between p-3">
          <div className="flex items-center gap-2">
            <PhaseIcon className={`w-4 h-4 ${isRunning && !isPaused ? 'text-indigo-400 animate-spin' : isPaused || isCompleteWarn ? 'text-amber-400' : isComplete ? 'text-emerald-400' : 'text-slate-400'}`} />
            <span className="text-xs font-medium text-slate-300 truncate">
              {isOfflineWaiting ? t('floating.offlinePause') : isPaused ? t('floating.pausedShort') : isCompleteWarn ? t('floating.warningsShort') : phaseLabel}
            </span>
          </div>
          <button
            onClick={() => setIsMinimized(false)}
            className="window-no-drag p-1 rounded hover:bg-slate-800 text-slate-500 hover:text-white"
          >
            <ExternalLink className="w-3 h-3" />
          </button>
        </div>
        
        {/* Mini progress bar */}
        <div className="h-1 bg-slate-800">
          <div 
            className={`h-full transition-all duration-300 ${
              isPaused || isCompleteWarn ? 'bg-amber-500' : isComplete ? 'bg-emerald-500' : 'bg-gradient-to-r from-indigo-500 to-violet-500'
            }`}
            style={{ width: `${progress.progress}%` }}
          />
        </div>
      </div>
    );
  }

  return (
    <div 
      className="relative window-drag bg-slate-900/95 backdrop-blur-xl border border-slate-700 rounded-xl shadow-2xl overflow-hidden"
      style={{ width: '420px' }}
    >
      {/* Confirmation Modal for Stop */}
      {showStopConfirm && (
        <div className="absolute inset-0 z-50 bg-slate-950/95 backdrop-blur-sm p-5 flex flex-col justify-center items-center text-center window-no-drag animate-in fade-in duration-150">
          <div className="w-10 h-10 rounded-full bg-rose-500/20 text-rose-400 flex items-center justify-center mb-3">
            <AlertCircle className="w-5 h-5" />
          </div>
          <h4 className="text-sm font-semibold text-white mb-1.5">{t('floating.stopConfirmTitle')}</h4>
          <p className="text-xs text-slate-400 mb-5 leading-relaxed max-w-[280px]">
            {t('floating.stopConfirmDesc')}
          </p>
          <div className="flex gap-2 w-full justify-center">
            <button
              onClick={() => setShowStopConfirm(false)}
              className="px-4 py-2 rounded-lg bg-slate-800 text-slate-300 hover:bg-slate-700 text-xs font-medium transition-colors"
            >
              {t('common.cancel')}
            </button>
            <button
              onClick={handleConfirmStop}
              className="px-4 py-2 rounded-lg bg-rose-600 text-white hover:bg-rose-500 text-xs font-semibold shadow-lg shadow-rose-600/20 transition-colors"
            >
              {t('floating.confirmStopBtn')}
            </button>
          </div>
        </div>
      )}

      {/* Header */}
      <div className="flex items-center justify-between p-4 border-b border-slate-800">
        <div className="flex items-center gap-3">
          <div className={`w-8 h-8 rounded-lg flex items-center justify-center ${
            isCompleteWarn ? 'bg-amber-500/20' :
            isComplete ? 'bg-emerald-500/20' : 
            isError ? 'bg-rose-500/20' : 
            isPaused ? 'bg-amber-500/20' :
            isStopped ? 'bg-slate-800' :
            'bg-indigo-500/20'
          }`}>
            <PhaseIcon className={`w-4 h-4 ${
              isCompleteWarn ? 'text-amber-400' :
              isComplete ? 'text-emerald-400' : 
              isError ? 'text-rose-400' : 
              isPaused ? 'text-amber-400' :
              isStopped ? 'text-slate-400' :
              'text-indigo-400 animate-spin'
            }`} />
          </div>
          <div>
            <h3 className="font-semibold text-white text-sm">
              {isOfflineWaiting ? t('floating.offlineWaitingTitle') : isPaused ? t('floating.pausedTitle') : isStopped ? t('floating.interruptedTitle') : isCompleteWarn ? t('floating.completedWithWarnings') : phaseLabel}
            </h3>
            <div className="flex items-center gap-2">
              <p className="text-xs text-slate-500">Axon Forge</p>
              <span className="px-1.5 py-0.5 rounded bg-indigo-500/20 text-indigo-400 text-[10px] font-bold border border-indigo-500/30">
                {version}
              </span>
            </div>
          </div>
        </div>
        
        <div className="flex items-center gap-2 window-no-drag">
          <LanguageSelector />
          <button
            onClick={() => setShowLogs(!showLogs)}
            className={`p-2 rounded-lg transition-colors ${
              showLogs ? 'bg-indigo-600 text-white' : 'text-slate-500 hover:bg-slate-800 hover:text-white'
            }`}
            title="Toggle Diagnostics"
          >
            <AlertCircle className="w-4 h-4" />
          </button>
          <button
            onClick={() => setIsMinimized(true)}
            className="p-2 rounded-lg hover:bg-slate-800 text-slate-500 hover:text-white transition-colors"
            title="Minimize"
          >
            <Minimize2 className="w-4 h-4" />
          </button>
          <button
            onClick={handleClose}
            className="p-2 rounded-lg hover:bg-rose-500/20 text-slate-500 hover:text-rose-400 transition-colors"
            title="Close"
          >
            <X className="w-4 h-4" />
          </button>
        </div>
      </div>

      {/* Content */}
      <div className="p-4 space-y-4">
        {/* Progress Message */}
        <p className="text-sm text-slate-300">
          {progress.message}
        </p>

        {/* Progress Bar */}
        <div className="space-y-1">
          <div className="flex items-center justify-between text-xs">
            <span className="text-slate-500">
              {isOfflineWaiting ? t('floating.waitingNetwork') : isPaused ? t('floating.pausedShort') : isStopped ? t('floating.stoppedShort') : isCompleteWarn ? t('floating.completedWithWarnings') : t('taskOverlay.progress')}
            </span>
            <span className="text-slate-400">{Math.round(progress.progress)}%</span>
          </div>
          <div className="h-2 bg-slate-800 rounded-full overflow-hidden">
            <div 
              className={`h-full rounded-full transition-all duration-300 ${
                isCompleteWarn ? 'bg-amber-500' :
                isComplete ? 'bg-emerald-500' : 
                isError ? 'bg-rose-500' : 
                isPaused ? 'bg-amber-500' :
                isStopped ? 'bg-slate-600' :
                'bg-gradient-to-r from-indigo-500 to-violet-500'
              }`}
              style={{ width: `${progress.progress}%` }}
            />
          </div>
        </div>

        {/* Completion Warnings Summary */}
        {isCompleteWarn && warningsList.length > 0 && (
          <div className="p-3 bg-amber-500/10 border border-amber-500/25 rounded-lg space-y-1.5 max-h-32 overflow-y-auto window-no-drag">
            <p className="text-xs font-semibold text-amber-300 flex items-center gap-1.5">
              <AlertCircle className="w-3.5 h-3.5 shrink-0" />
              {t('floating.remainingWarnings', { count: warningsList.length })}
            </p>
            <ul className="space-y-1 text-[11px] text-amber-200/90 list-disc pl-4">
              {warningsList.map((w, idx) => (
                <li key={idx} className="break-words">{w}</li>
              ))}
            </ul>
          </div>
        )}

        {/* URLs (if complete) */}
        {isComplete && progress.urls && (
          <div className="space-y-2 pt-2 border-t border-slate-800">
            <p className="text-xs text-slate-500 uppercase tracking-wider">Deployment URLs</p>
            <div className="space-y-1">
              {progress.urls.repo && (
                <a
                  href={progress.urls.repo}
                  onClick={(e) => {
                    e.preventDefault();
                    window.electronAPI.shell.openExternal(progress.urls.repo);
                  }}
                  className="flex items-center gap-2 text-sm text-indigo-400 hover:text-indigo-300"
                >
                  <ExternalLink className="w-3 h-3" />
                  View Repository
                </a>
              )}
              {progress.urls.site && (
                <a
                  href={progress.urls.site}
                  onClick={(e) => {
                    e.preventDefault();
                    window.electronAPI.shell.openExternal(progress.urls.site);
                  }}
                  className="flex items-center gap-2 text-sm text-emerald-400 hover:text-emerald-300"
                >
                  <ExternalLink className="w-3 h-3" />
                  View Live Site
                </a>
              )}
            </div>
          </div>
        )}

        {/* Diagnostics Logs */}
        {showLogs && (
          <div className="space-y-2 pt-2 border-t border-slate-800">
            <p className="text-[10px] text-slate-500 uppercase tracking-wider">Engine Logs</p>
            <div className="max-h-60 overflow-y-auto space-y-1 bg-black/30 rounded p-2 font-mono text-[10px]">
              {progress.history?.length > 0 ? (
                progress.history.slice().reverse().map((log, i) => (
                  <div key={i} className="flex gap-2">
                    <span className="text-slate-600">[{new Date(log.time).toLocaleTimeString([], { hour12: false, hour: '2-digit', minute: '2-digit', second: '2-digit' })}]</span>
                    <span className="text-slate-400">{log.msg}</span>
                  </div>
                ))
              ) : (
                <div className="text-slate-600 italic">No logs available...</div>
              )}
            </div>
          </div>
        )}

        {/* Error Message */}
        {isError && progress.error && (
          <div className="p-3 bg-rose-500/10 border border-rose-500/20 rounded-lg">
            <p className="text-sm text-rose-400">{progress.error}</p>
          </div>
        )}
      </div>

      {/* Footer Actions */}
      <div className="flex items-center justify-between p-4 border-t border-slate-800 window-no-drag">
        <div className="flex items-center gap-2">
          {/* Active Running (Not Paused, Not Stopped) */}
          {isRunning && !isPaused && (
            <>
              <button
                onClick={handlePause}
                disabled={isActionLoading}
                className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-amber-500/10 text-amber-400 hover:bg-amber-500/20 transition-colors text-xs font-medium"
                title={t('floating.pauseTooltip')}
              >
                <Pause className="w-3.5 h-3.5" />
                {t('common.pause')}
              </button>
              <button
                onClick={handleRequestStop}
                disabled={isActionLoading}
                className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-rose-500/10 text-rose-400 hover:bg-rose-500/20 transition-colors text-xs font-medium"
                title={t('floating.stopTooltip')}
              >
                <X className="w-3.5 h-3.5" />
                {t('common.stop')}
              </button>
            </>
          )}

          {/* Paused State */}
          {isPaused && (
            <>
              <button
                onClick={handleResume}
                disabled={isActionLoading}
                className="flex items-center gap-1.5 px-3.5 py-1.5 rounded-lg bg-emerald-600 text-white hover:bg-emerald-500 shadow-md shadow-emerald-600/20 transition-colors text-xs font-semibold"
                title={t('floating.resumeTooltip')}
              >
                <Play className="w-3.5 h-3.5" />
                {isOfflineWaiting ? t('floating.resumeNow') : t('common.resume')}
              </button>
              <button
                onClick={handleRequestStop}
                disabled={isActionLoading}
                className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-rose-500/10 text-rose-400 hover:bg-rose-500/20 transition-colors text-xs font-medium"
                title={t('floating.stopTooltip')}
              >
                <X className="w-3.5 h-3.5" />
                {t('common.stop')}
              </button>
            </>
          )}

          {/* Stopped or Interrupted Recovery State */}
          {isStopped && (
            <button
              onClick={handleResumeInterrupted}
              disabled={isActionLoading}
              className="flex items-center gap-1.5 px-3.5 py-1.5 rounded-lg bg-indigo-600 text-white hover:bg-indigo-500 shadow-md shadow-indigo-600/20 transition-colors text-xs font-semibold"
            >
              <Play className="w-3.5 h-3.5" />
              {t('floating.resumeWhereStopped')}
            </button>
          )}

          {/* Error State */}
          {isError && (
            <button
              onClick={handleRestart}
              disabled={isActionLoading}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-indigo-500/10 text-indigo-400 hover:bg-indigo-500/20 transition-colors text-xs font-medium"
            >
              <RotateCcw className="w-3.5 h-3.5" />
              {t('common.retry')}
            </button>
          )}
        </div>

        {/* Complete State */}
        {isComplete && (
          <button
            onClick={handleClose}
            className={`flex items-center gap-1.5 px-3.5 py-1.5 rounded-lg text-white text-xs font-semibold transition-colors ${
              isCompleteWarn
                ? 'bg-amber-600 hover:bg-amber-500'
                : 'bg-emerald-600 hover:bg-emerald-500'
            }`}
          >
            {isCompleteWarn ? <AlertCircle className="w-3.5 h-3.5" /> : <CheckCircle2 className="w-3.5 h-3.5" />}
            {isCompleteWarn ? t('common.close') : t('common.finish')}
          </button>
        )}
      </div>
    </div>
  );
}

export default FloatingProgress;
