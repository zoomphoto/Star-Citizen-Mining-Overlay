import React from "react";
import { api } from "../api";
import type { AppSnapshotDto, AttributeKind, OverlayColor } from "../types";
import {
  ColorPicker,
  ColorRankStrip,
  PlayersOrgsPausedBanner,
  SectionCard,
  Toggle,
} from "../components/ui";

interface OrgAttributesTabProps {
  snapshot: AppSnapshotDto;
  isDark: boolean;
  onRefresh: () => void;
}

const SPECIAL_RULES: { kind: AttributeKind; label: string }[] = [
  { kind: "Redacted", label: "Redacted Affiliate / Org" },
  { kind: "HiddenMainOrg", label: "Hidden Main Org" },
  { kind: "NoOrg", label: "No Organization (Unaffiliated)" },
];

export const OrgAttributesTab: React.FC<OrgAttributesTabProps> = ({
  snapshot,
  isDark,
  onRefresh,
}) => {
  const findRule = (
    kind: AttributeKind,
    val: string | null
  ): { color: OverlayColor; priority: number } | null => {
    const found = snapshot.social.org_rules.find(
      (r) =>
        r.kind === kind &&
        (r.value ?? "").toLowerCase() === (val ?? "").toLowerCase()
    );
    return found ? { color: found.color, priority: found.priority } : null;
  };

  const noMatchRule = findRule("NoMatch", null);
  const noMatchColor: OverlayColor = noMatchRule?.color ?? "Grey";

  const handleRuleChange = async (
    kind: AttributeKind,
    val: string | null,
    col: OverlayColor | null
  ) => {
    await api.setAttributeRule(kind, val, col);
    onRefresh();
  };

  return (
    <div className="flex flex-col gap-3 h-full min-h-0">
      <PlayersOrgsPausedBanner
        enabled={snapshot.settings.players_orgs_enabled}
        onResume={async () => {
          await api.togglePlayersOrgs();
          onRefresh();
        }}
      />

      <ColorRankStrip
        activeColors={snapshot.active_rule_colors}
        isDark={isDark}
        onMove={async (color, delta) => {
          await api.moveRuleColorRank(color, delta);
          onRefresh();
        }}
      />

      {/* Top Controls: Main Org Only + Tier 4 Fallback */}
      <div className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-surface)] px-3.5 py-2.5">
        <Toggle
          checked={snapshot.social.org_rules_main_org_only}
          label="Match main org only for attribute rules"
          onChange={async (checked) => {
            await api.setOrgRulesMainOrgOnly(checked);
            onRefresh();
          }}
        />
        <div className="flex items-center gap-2">
          <span className="text-xs text-[var(--text-muted)]">
            No Match Fallback Color (Tier 4)
          </span>
          <ColorPicker
            value={noMatchColor}
            align="right"
            isDark={isDark}
            onChange={async (col) => {
              if (!col) return;
              await api.setNoMatchColor(col);
              onRefresh();
            }}
          />
        </div>
      </div>

      {/* Scrollable Rule Grids */}
      <div className="flex-1 min-h-0 overflow-y-auto flex flex-col gap-3 pr-0.5">
        <SectionCard
          title="Special Membership Rules"
          subtitle="Tier 3 rules render < > angle brackets when matched"
        >
          <div className="grid grid-cols-1 md:grid-cols-3 gap-2.5">
            {SPECIAL_RULES.map(({ kind, label }) => {
              const cur = findRule(kind, null);
              return (
                <div
                  key={kind}
                  className="flex items-center justify-between gap-2 rounded-md border border-[var(--border-subtle)] bg-[var(--bg-app)]/60 px-3 py-2"
                >
                  <span className="text-xs text-[var(--text-primary)] truncate">
                    {label}
                  </span>
                  <div className="flex items-center gap-1.5 shrink-0">
                    {cur && (
                      <span className="font-mono-tabular text-[11px] text-[var(--text-muted)]">
                        #{cur.priority}
                      </span>
                    )}
                    <ColorPicker
                      value={cur?.color ?? null}
                      allowOff
                      size="xs"
                      align="right"
                      isDark={isDark}
                      onChange={(c) => handleRuleChange(kind, null, c)}
                    />
                  </div>
                </div>
              );
            })}
          </div>
        </SectionCard>

        <SectionCard
          title={`Organization Archetypes (${snapshot.vocab.archetypes.length})`}
        >
          <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-2.5">
            {snapshot.vocab.archetypes.map((arch) => {
              const cur = findRule("Archetype", arch);
              return (
                <div
                  key={arch}
                  className="flex items-center justify-between gap-2 rounded-md border border-[var(--border-subtle)] bg-[var(--bg-app)]/60 px-3 py-2"
                >
                  <span className="text-xs text-[var(--text-primary)] truncate">
                    {arch}
                  </span>
                  <div className="flex items-center gap-1.5 shrink-0">
                    {cur && (
                      <span className="font-mono-tabular text-[11px] text-[var(--text-muted)]">
                        #{cur.priority}
                      </span>
                    )}
                    <ColorPicker
                      value={cur?.color ?? null}
                      allowOff
                      size="xs"
                      align="right"
                      isDark={isDark}
                      onChange={(c) => handleRuleChange("Archetype", arch, c)}
                    />
                  </div>
                </div>
              );
            })}
          </div>
        </SectionCard>

        <SectionCard
          title={`Organization Activities (${snapshot.vocab.activities.length})`}
        >
          <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-2.5">
            {snapshot.vocab.activities.map((act) => {
              const cur = findRule("Activity", act);
              return (
                <div
                  key={act}
                  className="flex items-center justify-between gap-2 rounded-md border border-[var(--border-subtle)] bg-[var(--bg-app)]/60 px-3 py-2"
                >
                  <span className="text-xs text-[var(--text-primary)] truncate">
                    {act}
                  </span>
                  <div className="flex items-center gap-1.5 shrink-0">
                    {cur && (
                      <span className="font-mono-tabular text-[11px] text-[var(--text-muted)]">
                        #{cur.priority}
                      </span>
                    )}
                    <ColorPicker
                      value={cur?.color ?? null}
                      allowOff
                      size="xs"
                      align="right"
                      isDark={isDark}
                      onChange={(c) => handleRuleChange("Activity", act, c)}
                    />
                  </div>
                </div>
              );
            })}
          </div>
        </SectionCard>
      </div>
    </div>
  );
};
