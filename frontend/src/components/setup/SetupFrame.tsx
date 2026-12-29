import type { ReactNode } from 'react';
import { Check } from 'lucide-react';
import { motion } from 'framer-motion';
import { useI18n } from '@/i18n';
import { isTauri } from '@/lib/platform';
import { MacTrafficLights, WinControls, useIsMac } from '@/components/layout/WindowControls';

const isDesktop = isTauri();

/** Window, logo and progress around the steps of the setup. */
export function SetupFrame({ steps, step, children }: { steps: readonly string[]; step: number; children: ReactNode }) {
  const { t } = useI18n();
  const isMac = useIsMac();

  return (
    <div
      className="login-bg flex min-h-screen flex-col overflow-y-auto"
      style={{ fontFamily: "'DM Sans', sans-serif" }}
    >
      {isDesktop && (
        <div className="relative flex h-10 shrink-0 items-center gap-2 px-4 select-none">
          <div data-tauri-drag-region className="absolute inset-x-0 top-0 z-0 h-3" />
          <div className="relative z-10">{isMac ? <MacTrafficLights /> : <div />}</div>
          <div className="flex-1" />
          <div className="relative z-10">{!isMac ? <WinControls /> : <div />}</div>
        </div>
      )}

      <div className="relative z-10 flex flex-1 items-center justify-center px-4 py-4">
        <div className="w-full max-w-xl">
          {/* Header */}
          <motion.div
            className="mb-3 flex items-center justify-center gap-3"
            initial={{ opacity: 0, y: -12 }}
            animate={{ opacity: 1, y: 0 }}
            transition={{ duration: 0.4, ease: 'easeOut' }}
          >
            <img
              src="/logo.png"
              alt="Maravilla Konto"
              className="h-8 w-8 rounded-lg"
            />
            <div>
              <h1
                className="text-base tracking-wide text-white drop-shadow-sm leading-tight"
                style={{ fontFamily: "'DM Serif Display', serif" }}
              >
                Maravilla Konto
              </h1>
              <p className="text-[9px] font-light tracking-widest uppercase text-white/45">
                {t('setup.subtitle', 'Setup Wizard')}
              </p>
            </div>
          </motion.div>

          {steps.length > 1 && <motion.div
            className="mb-3"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            transition={{ delay: 0.15, duration: 0.4 }}
          >
            <div className="flex items-center justify-center">
              {steps.map((s, i) => (
                <div key={s} className="flex items-center">
                  <div className="flex flex-col items-center">
                    <motion.div
                      className={`relative flex h-7 w-7 items-center justify-center rounded-full text-[11px] font-semibold transition-colors duration-500 ${
                        i <= step
                          ? 'bg-white/90 text-[#1B2B4B] shadow-md'
                          : 'bg-white/15 text-white/50 border border-white/20'
                      }`}
                      animate={i === step ? { scale: [1, 1.08, 1] } : { scale: 1 }}
                      transition={{ duration: 0.35, ease: 'easeInOut' }}
                    >
                      {i < step ? (
                        <Check className="h-3.5 w-3.5" strokeWidth={3} />
                      ) : (
                        i + 1
                      )}
                    </motion.div>
                    <span className="mt-1.5 text-[9px] font-medium tracking-wider uppercase text-white/40 hidden sm:block">
                      {t(`setup.step_${s}`, s)}
                    </span>
                  </div>
                  {i < steps.length - 1 && (
                    <div className="mx-2 h-px w-8 sm:w-12 relative">
                      <div className="absolute inset-0 bg-white/15" />
                      <motion.div
                        className="absolute inset-y-0 left-0 bg-white/60"
                        initial={false}
                        animate={{ width: i < step ? '100%' : '0%' }}
                        transition={{ duration: 0.4, ease: 'easeInOut' }}
                      />
                    </div>
                  )}
                </div>
              ))}
            </div>
          </motion.div>}

          {children}

          {/* Footer */}
          <motion.p
            className="mt-3 text-center text-[10px] tracking-wider text-white/25"
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            transition={{ delay: 0.6 }}
          >
            POWERED BY MARAVILLA LABS
          </motion.p>
        </div>
      </div>
    </div>
  );
}
