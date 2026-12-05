import React, { useEffect, useRef, useState } from "react";
import { ChevronDown, ChevronLeft, ChevronRight, PauseCircle } from "lucide-react";
import {
  OVERLAY_COLORS,
  OVERLAY_COLOR_HEX,
  type OverlayColor,
  keyboardEventToHotkeyChord,
} from "../types";

export function cn(...classes: Array<string | false | null | undefined>): string {
  return classes.filter(Boolean).join(" ");
}

export function colorHex(color: OverlayColor, isDark: boolean): string {
  return isDark ? OVERLAY_COLOR_HEX[color].dark : OVERLAY_COLOR_HEX[color].light;
}

// ============================================================================
// Button
// ============================================================================

interface ButtonProps extends React.ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: "primary" | "secondary" | "ghost" | "danger";
  size?: "xs" | "sm" | "md";
}

export const Button: React.FC<ButtonProps> = ({
  variant = "secondary",
  size = "sm",
  className = "",
  children,
  ...rest
}) => {
  const base =
    "inline-flex items-center justify-center gap-1.5 rounded-md font-medium transition-all duration-150 focus:outline-none focus-visible:ring-2 focus-visible:ring-cyan-500/50 disabled:opacity-45 disabled:pointer-events-none cursor-pointer whitespace-nowrap";

  const sizes: Record<NonNullable<ButtonProps["size"]>, string> = {
    xs: "h-6 px-2 text-[11px]",
    sm: "h-7 px-2.5 text-xs",
    md: "h-8 px-3 text-xs",
  };

  const variants: Record<NonNullable<ButtonProps["variant"]>, string> = {
    primary:
      "bg-cyan-500 text-zinc-950 hover:bg-cyan-400 active:bg-cyan-500 shadow-xs font-semibold",
    secondary:
      "bg-[var(--bg-elevated)] text-[var(--text-primary)] border border-[var(--border-subtle)] hover:bg-[var(--bg-hover)] hover:border-[var(--border-strong)]",
    ghost:
      "text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-hover)]",
    danger:
      "bg-red-500/10 text-red-500 border border-red-500/25 hover:bg-red-500/20 hover:border-red-500/40",
  };

  return (
    <button
      type="button"
      className={`${base} ${sizes[size]} ${variants[variant]} ${className}`}
      {...rest}
    >
      {children}
    </button>
  );
};

// ============================================================================
// TextInput
// ============================================================================

export const TextInput = React.forwardRef<
  HTMLInputElement,
  React.InputHTMLAttributes<HTMLInputElement>
>(({ className = "", ...rest }, ref) => (
  <input
    ref={ref}
    className={`h-7 rounded-md border border-[var(--border-subtle)] bg-[var(--bg-app)] px-2.5 text-xs text-[var(--text-primary)] placeholder:text-[var(--text-muted)] transition-colors focus:border-cyan-500/60 focus:outline-none focus:ring-2 focus:ring-cyan-500/15 disabled:opacity-50 ${className}`}
    {...rest}
  />
));
TextInput.displayName = "TextInput";

// ============================================================================
// Select
// ============================================================================

export const Select: React.FC<React.SelectHTMLAttributes<HTMLSelectElement>> = ({
  className = "",
  children,
  ...rest
}) => (
  <select
    className={`h-7 rounded-md border border-[var(--border-subtle)] bg-[var(--bg-elevated)] px-2 text-xs text-[var(--text-primary)] transition-colors hover:border-[var(--border-strong)] focus:border-cyan-500/60 focus:outline-none focus:ring-2 focus:ring-cyan-500/15 disabled:opacity-50 cursor-pointer ${className}`}
    {...rest}
  >
    {children}
  </select>
);

// ============================================================================
// Toggle Switch
// ============================================================================

interface ToggleProps {
  checked: boolean;
  onChange: (checked: boolean) => void;
  label?: string;
  description?: string;
  disabled?: boolean;
  title?: string;
}

export const Toggle: React.FC<ToggleProps> = ({
  checked,
  onChange,
  label,
  description,
  disabled,
  title,
}) => (
  <label
    title={title}
    className={`inline-flex items-start gap-2.5 select-none ${
      disabled ? "opacity-45 pointer-events-none" : "cursor-pointer"
    }`}
  >
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={`relative mt-0.5 inline-flex h-4 w-7 shrink-0 items-center rounded-full border transition-colors duration-150 focus:outline-none focus-visible:ring-2 focus-visible:ring-cyan-500/50 cursor-pointer ${
        checked
          ? "bg-cyan-500 border-cyan-500"
          : "bg-[var(--bg-elevated)] border-[var(--border-strong)]"
      }`}
    >
      <span
        className={`inline-block h-3 w-3 rounded-full bg-white shadow-xs transition-transform duration-150 ${
          checked ? "translate-x-3" : "translate-x-0.5"
        }`}
      />
    </button>
    {(label || description) && (
      <span className="flex flex-col">
        {label && (
          <span className="text-xs font-medium text-[var(--text-primary)] leading-snug">
            {label}
          </span>
        )}
        {description && (
          <span className="text-[11px] text-[var(--text-muted)] leading-snug mt-0.5">
            {description}
          </span>
        )}
      </span>
    )}
  </label>
);

// ============================================================================
// Section Card
// ============================================================================

interface SectionCardProps {
  title: string;
  subtitle?: string;
  right?: React.ReactNode;
  children: React.ReactNode;
  className?: string;
}

export const SectionCard: React.FC<SectionCardProps> = ({
  title,
  subtitle,
  right,
  children,
  className = "",
}) => (
  <section
    className={`rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-surface)] ${className}`}
  >
    <div className="flex items-center justify-between gap-3 border-b border-[var(--border-subtle)] px-4 py-2.5">
      <div className="min-w-0">
        <h3 className="text-[11px] font-semibold uppercase tracking-wider text-[var(--text-secondary)]">
          {title}
        </h3>
        {subtitle && (
          <p className="text-[11px] text-[var(--text-muted)] mt-0.5">{subtitle}</p>
        )}
      </div>
      {right && <div className="flex items-center gap-2 shrink-0">{right}</div>}
    </div>
    <div className="p-4">{children}</div>
  </section>
);

// ============================================================================
// ColorPicker (9 OverlayColors + optional Off)
// ============================================================================

interface ColorPickerProps {
  value: OverlayColor | null;
  onChange: (color: OverlayColor | null) => void;
  allowOff?: boolean;
  isDark?: boolean;
  size?: "xs" | "sm";
  align?: "left" | "right";
}

export const ColorPicker: React.FC<ColorPickerProps> = ({
  value,
  onChange,
  allowOff = false,
  isDark = true,
  size = "sm",
  align = "left",
}) => {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onDocClick = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    const onEsc = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    document.addEventListener("mousedown", onDocClick);
    document.addEventListener("keydown", onEsc);
    return () => {
      document.removeEventListener("mousedown", onDocClick);
      document.removeEventListener("keydown", onEsc);
    };
  }, [open]);

  const currentHex = value ? colorHex(value, isDark) : undefined;
  const heightCls = size === "xs" ? "h-6 px-2 text-[11px]" : "h-7 px-2.5 text-xs";

  return (
    <div ref={ref} className="relative inline-block">
      <button
        type="button"
        onClick={() => setOpen((o) => !o)}
        className={`inline-flex items-center justify-between gap-2 min-w-[96px] rounded-md border border-[var(--border-subtle)] bg-[var(--bg-elevated)] hover:bg-[var(--bg-hover)] hover:border-[var(--border-strong)] transition-colors cursor-pointer ${heightCls}`}
      >
        <span className="inline-flex items-center gap-1.5 font-medium">
          {value ? (
            <>
              <span
                className="h-2.5 w-2.5 rounded-full shrink-0"
                style={{ backgroundColor: currentHex }}
              />
              <span style={{ color: currentHex }}>{value}</span>
            </>
          ) : (
            <>
              <span className="h-2.5 w-2.5 rounded-full border border-[var(--border-strong)] shrink-0" />
              <span className="text-[var(--text-muted)]">Off</span>
            </>
          )}
        </span>
        <ChevronDown className="h-3 w-3 text-[var(--text-muted)] shrink-0" />
      </button>

      {open && (
        <div
          className={`absolute z-50 mt-1 w-36 rounded-lg border border-[var(--border-strong)] bg-[var(--bg-surface)] p-1 shadow-xl ${
            align === "right" ? "right-0" : "left-0"
          }`}
        >
          {allowOff && (
            <button
              type="button"
              onClick={() => {
                onChange(null);
                setOpen(false);
              }}
              className={`flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-xs transition-colors cursor-pointer ${
                value === null
                  ? "bg-[var(--bg-hover)] text-[var(--text-primary)] font-medium"
                  : "text-[var(--text-muted)] hover:bg-[var(--bg-hover)]"
              }`}
            >
              <span className="h-2.5 w-2.5 rounded-full border border-[var(--border-strong)]" />
              Off
            </button>
          )}
          {OVERLAY_COLORS.map((col) => {
            const hex = colorHex(col, isDark);
            const active = value === col;
            return (
              <button
                key={col}
                type="button"
                onClick={() => {
                  onChange(col);
                  setOpen(false);
                }}
                className={`flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-xs transition-colors cursor-pointer ${
                  active
                    ? "bg-[var(--bg-hover)] font-semibold"
                    : "hover:bg-[var(--bg-hover)]"
                }`}
              >
                <span
                  className="h-2.5 w-2.5 rounded-full shrink-0"
                  style={{ backgroundColor: hex }}
                />
                <span style={{ color: hex }}>{col}</span>
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
};

// ============================================================================
// ColorRankStrip (1..9 Priority Strip)
// ============================================================================

interface ColorRankStripProps {
  activeColors: OverlayColor[];
  onMove: (color: OverlayColor, delta: number) => void;
  isDark?: boolean;
}

export const ColorRankStrip: React.FC<ColorRankStripProps> = ({
  activeColors,
  onMove,
  isDark = true,
}) => (
  <div className="flex flex-wrap items-center gap-2 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-surface)] px-3.5 py-2">
    <span className="text-[11px] font-medium text-[var(--text-muted)] mr-1">
      Color Priority <span className="opacity-70">(1 = highest)</span>
    </span>
    {activeColors.length === 0 ? (
      <span className="text-[11px] italic text-[var(--text-muted)]">
        Assign colors below to rank them.
      </span>
    ) : (
      activeColors.map((col, idx) => {
        const hex = colorHex(col, isDark);
        return (
          <div
            key={col}
            className="inline-flex items-center gap-1 rounded-md border bg-[var(--bg-elevated)] px-1.5 py-0.5 text-[11px]"
            style={{ borderColor: `${hex}55` }}
          >
            {idx > 0 && (
              <button
                type="button"
                title="Raise priority"
                onClick={() => onMove(col, -1)}
                className="rounded p-0.5 text-[var(--text-muted)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)] cursor-pointer"
              >
                <ChevronLeft className="h-3 w-3" />
              </button>
            )}
            <span
              className="h-2 w-2 rounded-full shrink-0"
              style={{ backgroundColor: hex }}
            />
            <span className="font-mono-tabular font-semibold" style={{ color: hex }}>
              #{idx + 1} {col}
            </span>
            {idx + 1 < activeColors.length && (
              <button
                type="button"
                title="Lower priority"
                onClick={() => onMove(col, 1)}
                className="rounded p-0.5 text-[var(--text-muted)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)] cursor-pointer"
              >
                <ChevronRight className="h-3 w-3" />
              </button>
            )}
          </div>
        );
      })
    )}
  </div>
);

// ============================================================================
// Players & Orgs CPU Saver Paused Banner
// ============================================================================

export const PlayersOrgsPausedBanner: React.FC<{
  enabled: boolean;
  onResume: () => void;
}> = ({ enabled, onResume }) => {
  if (enabled) return null;
  return (
    <div className="flex items-center justify-between gap-3 rounded-lg border border-amber-500/35 bg-amber-500/10 px-3.5 py-2 text-xs">
      <div className="flex items-center gap-2 text-amber-600 dark:text-amber-300">
        <PauseCircle className="h-4 w-4 shrink-0" />
        <span>
          <strong>Players &amp; Orgs overlay is paused (CPU Saver)</strong> — nameplate OCR,
          tracking, brackets, and side panel are off.
        </span>
      </div>
      <Button size="xs" variant="secondary" onClick={onResume}>
        Resume
      </Button>
    </div>
  );
};

// ============================================================================
// HotkeyRecorder (Click to record keyboard chord)
// ============================================================================

interface HotkeyRecorderProps {
  value: string;
  onRecord: (chord: string) => void;
}

export const HotkeyRecorder: React.FC<HotkeyRecorderProps> = ({ value, onRecord }) => {
  const [recording, setRecording] = useState(false);

  useEffect(() => {
    if (!recording) return;
    const onKeyDown = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.code === "Escape") {
        setRecording(false);
        return;
      }
      const chord = keyboardEventToHotkeyChord(e);
      if (chord) {
        setRecording(false);
        onRecord(chord);
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => window.removeEventListener("keydown", onKeyDown, true);
  }, [recording, onRecord]);

  return (
    <button
      type="button"
      onClick={() => setRecording((r) => !r)}
      className={`h-7 min-w-[140px] rounded-md border px-2.5 text-xs font-mono-tabular transition-all cursor-pointer ${
        recording
          ? "border-cyan-500 bg-cyan-500/15 text-cyan-400 ring-2 ring-cyan-500/20"
          : "border-[var(--border-subtle)] bg-[var(--bg-app)] text-[var(--text-primary)] hover:border-[var(--border-strong)] hover:bg-[var(--bg-hover)]"
      }`}
    >
      {recording ? "Press keys… (Esc)" : value}
    </button>
  );
};
