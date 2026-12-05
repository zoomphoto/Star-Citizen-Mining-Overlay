import React, { useEffect, useMemo, useState } from "react";
import {
  Check,
  Compass,
  Crosshair,
  Download,
  Eye,
  Pencil,
  Plus,
  Radio,
  Search,
  Star,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import { api } from "../api";
import {
  WAYPOINT_PRIORITIES,
  type AppSnapshotDto,
  type OverlayColor,
  type WaypointPriority,
} from "../types";
import {
  Button,
  ColorPicker,
  Select,
  TextInput,
  Toggle,
  colorHex,
} from "../components/ui";

interface WaypointsTabProps {
  snapshot: AppSnapshotDto;
  isDark: boolean;
  onRefresh: () => void;
}

export const WaypointsTab: React.FC<WaypointsTabProps> = ({
  snapshot,
  isDark,
  onRefresh,
}) => {
  const teamEnabled = snapshot.settings.team_sync_enabled;
  const [newName, setNewName] = useState("");
  const [newColor, setNewColor] = useState<OverlayColor>("Cyan");
  const [newPriority, setNewPriority] = useState<WaypointPriority>("Normal");
  const [newBroadcast, setNewBroadcast] = useState(teamEnabled);
  const [pasteCoords, setPasteCoords] = useState("");
  const [filter, setFilter] = useState("");
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editName, setEditName] = useState("");
  const [editNotes, setEditNotes] = useState("");

  useEffect(() => {
    setNewBroadcast(teamEnabled);
  }, [teamEnabled]);

  const trackedList = useMemo(
    () => snapshot.waypoints.filter((w) => w.is_tracked),
    [snapshot.waypoints]
  );
  const primaryWp = useMemo(
    () =>
      snapshot.waypoints.find((w) => w.is_primary) ??
      trackedList[0] ??
      null,
    [snapshot.waypoints, trackedList]
  );

  const filtered = useMemo(() => {
    const q = filter.trim().toLowerCase();
    if (!q) return snapshot.waypoints;
    return snapshot.waypoints.filter((w) => {
      const wp = w.waypoint;
      return (
        wp.name.toLowerCase().includes(q) ||
        (wp.zone ?? "").toLowerCase().includes(q) ||
        (wp.local_zone ?? "").toLowerCase().includes(q) ||
        (wp.notes ?? "").toLowerCase().includes(q)
      );
    });
  }, [snapshot.waypoints, filter]);

  const posFix = snapshot.position_fix;

  const handleSaveCurrent = async () => {
    await api.saveCurrentWaypoint(
      newName.trim() || null,
      newColor,
      newPriority,
      teamEnabled && newBroadcast
    );
    setNewName("");
    onRefresh();
  };

  const handleAddFromCoords = async () => {
    if (!pasteCoords.trim()) return;
    try {
      await api.addWaypointFromCoords(
        pasteCoords,
        newName.trim() || null,
        newColor,
        newPriority,
        teamEnabled && newBroadcast
      );
      setPasteCoords("");
      setNewName("");
      onRefresh();
    } catch {
      onRefresh();
    }
  };

  return (
    <div className="flex flex-col gap-3 h-full min-h-0">
      {/* Position Lock & Quick-Add Panel */}
      <div className="rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-3.5 flex flex-col gap-3">
        {/* Live Fix Row */}
        <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
          <div className="flex items-center gap-2 min-w-0">
            <span
              className={`h-2 w-2 rounded-full shrink-0 ${
                posFix.has_any ? "bg-emerald-400" : "bg-zinc-500"
              }`}
            />
            {posFix.has_any ? (
              <span className="text-emerald-600 dark:text-emerald-400 font-medium truncate">
                {posFix.zone_locked
                  ? `Zone Lock [${posFix.zone_label}]`
                  : `Position Lock [${posFix.zone_label ?? "Deep Space"}]`}
                <span className="font-mono-tabular text-[var(--text-secondary)] font-normal ml-2">
                  {posFix.x_km?.toFixed(1)}, {posFix.y_km?.toFixed(1)},{" "}
                  {posFix.z_km?.toFixed(1)} km
                </span>
                {posFix.zone_locked && (
                  <span className="text-[11px] text-[var(--text-muted)] font-normal ml-1.5">
                    (zero rotation drift)
                  </span>
                )}
              </span>
            ) : (
              <span className="text-[var(--text-muted)]">
                No Position Lock — enable{" "}
                <code className="font-mono-tabular">r_DisplayInfo 2/3</code> or run{" "}
                <code className="font-mono-tabular">/showlocation</code>
              </span>
            )}
          </div>

          <span className="font-mono-tabular text-[11px] text-cyan-600 dark:text-cyan-400 shrink-0">
            {snapshot.settings.hotkey_save_waypoint} quick •{" "}
            {snapshot.settings.hotkey_broadcast_poi} broadcast
          </span>
        </div>

        {/* Save Current Position Row */}
        <div className="flex flex-wrap items-center gap-2">
          <TextInput
            value={newName}
            onChange={(e) => setNewName(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") handleSaveCurrent();
            }}
            placeholder="POI Name (optional — defaults to POI #N)…"
            className="w-56"
          />
          <ColorPicker
            value={newColor}
            onChange={(c) => c && setNewColor(c)}
            isDark={isDark}
          />
          <Select
            value={newPriority}
            onChange={(e) => setNewPriority(e.target.value as WaypointPriority)}
            title="Waypoint priority"
          >
            {WAYPOINT_PRIORITIES.map((p) => (
              <option key={p} value={p}>
                Priority: {p}
              </option>
            ))}
          </Select>

          {teamEnabled && (
            <Toggle
              checked={newBroadcast}
              onChange={setNewBroadcast}
              label="Broadcast"
              title="Broadcast to your Firebase team room (High-priority POIs auto-appear on everyone's HUD)"
            />
          )}

          <Button variant="primary" onClick={handleSaveCurrent}>
            {teamEnabled && newBroadcast ? (
              <>
                <Radio className="h-3.5 w-3.5" />
                Save &amp; Broadcast
              </>
            ) : (
              <>
                <Plus className="h-3.5 w-3.5" />
                Save Position
              </>
            )}
          </Button>

          <Button
            variant="secondary"
            onClick={() => api.showTestOverlay("Waypoint")}
            title="Preview directional waypoint compass & ring marker on your desktop for 15s"
          >
            <Eye className="h-3.5 w-3.5" />
            Preview HUD
          </Button>
        </div>

        {/* Paste Coords + Filter + Import/Export */}
        <div className="flex flex-wrap items-center justify-between gap-2 pt-2 border-t border-[var(--border-subtle)]">
          <div className="flex flex-wrap items-center gap-2">
            <TextInput
              value={pasteCoords}
              onChange={(e) => setPasteCoords(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") handleAddFromCoords();
              }}
              placeholder="Paste /showlocation coords (x:... y:... z:…)…"
              className="w-72 font-mono-tabular"
            />
            <Button variant="secondary" onClick={handleAddFromCoords}>
              <Plus className="h-3.5 w-3.5" />
              Add from Coords
            </Button>
          </div>

          <div className="flex items-center gap-1.5">
            <div className="relative">
              <Search className="h-3.5 w-3.5 text-[var(--text-muted)] absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
              <TextInput
                value={filter}
                onChange={(e) => setFilter(e.target.value)}
                placeholder="Filter POIs…"
                className="w-36 pl-7"
              />
            </div>
            <Button
              size="xs"
              variant="secondary"
              onClick={async () => {
                await api.importWaypointsDialog();
                onRefresh();
              }}
            >
              <Download className="h-3 w-3" />
              Import
            </Button>
            <Button
              size="xs"
              variant="secondary"
              onClick={async () => {
                await api.exportWaypointsDialog();
                onRefresh();
              }}
            >
              <Upload className="h-3 w-3" />
              Export
            </Button>
          </div>
        </div>
      </div>

      {/* Active / Primary Beacon Banner */}
      {primaryWp && (
        <div
          className="flex flex-wrap items-center justify-between gap-2 rounded-lg border px-3.5 py-2 text-xs"
          style={{
            borderColor: `${colorHex(primaryWp.waypoint.color, isDark)}88`,
            backgroundColor: `${colorHex(primaryWp.waypoint.color, isDark)}14`,
          }}
        >
          <div className="flex flex-wrap items-center gap-2">
            <span
              className="text-[11px] font-semibold uppercase tracking-wider"
              style={{ color: colorHex(primaryWp.waypoint.color, isDark) }}
            >
              {trackedList.length > 1 ? "Primary Beacon" : "Active Beacon"}
            </span>
            <span className="font-semibold text-[var(--text-primary)]">
              {primaryWp.waypoint.name}
            </span>
            {trackedList.length > 1 && (
              <span className="rounded bg-cyan-500/15 px-1.5 py-0.5 text-[10px] font-medium text-cyan-500">
                +{trackedList.length - 1} more tracked
              </span>
            )}
            <span className="font-mono-tabular text-[var(--text-secondary)]">
              {primaryWp.distance_formatted
                ? primaryWp.distance_zone_locked
                  ? `${primaryWp.distance_formatted} away (Zone Locked: ${
                      primaryWp.waypoint.local_zone ?? ""
                    })`
                  : `${primaryWp.distance_formatted} away`
                : "Waiting for live position"}
            </span>
          </div>

          <Button
            size="xs"
            variant="secondary"
            onClick={async () => {
              await api.untrackAllWaypoints();
              onRefresh();
            }}
          >
            <X className="h-3 w-3" />
            {trackedList.length > 1 ? "Unload All" : "Unload Beacon"}
          </Button>
        </div>
      )}

      {/* Count line */}
      <div className="px-0.5 text-xs text-[var(--text-secondary)]">
        Showing <strong className="text-[var(--text-primary)]">{filtered.length}</strong> of{" "}
        <strong className="text-[var(--text-primary)]">
          {snapshot.waypoints.length}
        </strong>{" "}
        saved POIs — stored in{" "}
        <code className="font-mono-tabular text-[var(--text-primary)]">Config/waypoints.json</code>
      </div>

      {/* Waypoints List */}
      <div className="flex-1 min-h-0 overflow-y-auto flex flex-col gap-2 pr-0.5">
        {filtered.length === 0 ? (
          <div className="flex flex-col items-center justify-center rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-surface)] py-14 text-center px-6">
            <Compass className="h-8 w-8 text-[var(--text-muted)] opacity-40 mb-2" />
            <p className="text-xs font-medium text-[var(--text-secondary)]">
              No POIs saved yet
            </p>
            <p className="text-[11px] text-[var(--text-muted)] mt-1 max-w-sm">
              Press{" "}
              <code className="font-mono-tabular">
                {snapshot.settings.hotkey_save_waypoint}
              </code>{" "}
              in flight to quick-drop a POI, or{" "}
              <code className="font-mono-tabular">
                {snapshot.settings.hotkey_broadcast_poi}
              </code>{" "}
              to name and broadcast a beacon to your team.
            </p>
          </div>
        ) : (
          filtered.map((item) => {
            const wp = item.waypoint;
            const hex = colorHex(wp.color, isDark);
            const isEditing = editingId === wp.id;

            return (
              <div
                key={wp.id}
                className="rounded-lg border bg-[var(--bg-surface)] px-3.5 py-2.5 transition-colors"
                style={{
                  borderColor: item.is_tracked
                    ? `${hex}${item.is_primary ? "aa" : "66"}`
                    : "var(--border-subtle)",
                }}
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  {isEditing ? (
                    <div className="flex flex-wrap items-center gap-2 flex-1">
                      <TextInput
                        value={editName}
                        onChange={(e) => setEditName(e.target.value)}
                        onKeyDown={async (e) => {
                          if (e.key === "Enter") {
                            await api.updateWaypoint(wp.id, {
                              name: editName,
                              notes: editNotes,
                            });
                            setEditingId(null);
                            onRefresh();
                          }
                        }}
                        placeholder="POI Name"
                        className="w-44"
                        autoFocus
                      />
                      <TextInput
                        value={editNotes}
                        onChange={(e) => setEditNotes(e.target.value)}
                        placeholder="Optional notes…"
                        className="w-56"
                      />
                      <Button
                        size="xs"
                        variant="primary"
                        onClick={async () => {
                          await api.updateWaypoint(wp.id, {
                            name: editName,
                            notes: editNotes,
                          });
                          setEditingId(null);
                          onRefresh();
                        }}
                      >
                        <Check className="h-3 w-3" />
                        Save
                      </Button>
                      <Button
                        size="xs"
                        variant="ghost"
                        onClick={() => setEditingId(null)}
                      >
                        Cancel
                      </Button>
                    </div>
                  ) : (
                    <div className="flex flex-wrap items-center gap-2 min-w-0">
                      {wp.priority !== "Normal" && (
                        <span
                          className={`rounded px-1.5 py-0.5 text-[10px] font-semibold uppercase tracking-wide ${
                            wp.priority === "High"
                              ? "bg-red-500/15 text-red-500"
                              : "bg-[var(--bg-elevated)] text-[var(--text-muted)]"
                          }`}
                        >
                          {wp.priority}
                        </span>
                      )}
                      <span
                        className="h-2 w-2 rounded-full shrink-0"
                        style={{ backgroundColor: hex }}
                      />
                      <span
                        className="text-sm font-semibold truncate"
                        style={{ color: hex }}
                      >
                        {wp.name}
                      </span>
                      {wp.created_by && (
                        <span className="inline-flex items-center gap-1 rounded bg-cyan-500/10 px-1.5 py-0.5 text-[10px] font-medium text-cyan-500">
                          <Radio className="h-2.5 w-2.5" />
                          {wp.created_by}
                        </span>
                      )}
                      {item.distance_formatted && (
                        <span
                          className={`font-mono-tabular text-xs font-semibold ${
                            item.distance_zone_locked
                              ? "text-emerald-500"
                              : "text-[var(--text-primary)]"
                          }`}
                        >
                          {item.distance_formatted}
                        </span>
                      )}
                      {wp.local_zone ? (
                        <span className="rounded bg-cyan-500/10 px-1.5 py-0.5 text-[10px] font-mono-tabular text-cyan-500">
                          ZONE: {wp.local_zone}
                        </span>
                      ) : wp.zone ? (
                        <span className="rounded bg-[var(--bg-elevated)] px-1.5 py-0.5 text-[10px] text-[var(--text-muted)]">
                          {wp.zone}
                        </span>
                      ) : null}
                      <span className="font-mono-tabular text-[11px] text-[var(--text-muted)]">
                        ({item.display_x_km.toFixed(1)}, {item.display_y_km.toFixed(1)},{" "}
                        {item.display_z_km.toFixed(1)} km)
                      </span>
                    </div>
                  )}

                  {/* Row Actions */}
                  <div className="flex items-center gap-1.5 shrink-0">
                    {item.is_tracked ? (
                      <>
                        {!item.is_primary && (
                          <Button
                            size="xs"
                            variant="ghost"
                            title="Promote to primary top compass card"
                            onClick={async () => {
                              await api.trackWaypoint(wp.id, true, true);
                              onRefresh();
                            }}
                          >
                            <Star className="h-3 w-3" />
                          </Button>
                        )}
                        <Button
                          size="xs"
                          variant="secondary"
                          className="text-emerald-500 border-emerald-500/30"
                          title="Click to untrack from HUD"
                          onClick={async () => {
                            await api.trackWaypoint(wp.id, false, false);
                            onRefresh();
                          }}
                        >
                          {item.is_primary ? (
                            <>
                              <Star className="h-3 w-3 fill-current" />
                              Primary
                            </>
                          ) : (
                            <>
                              <Check className="h-3 w-3" />
                              Tracked
                            </>
                          )}
                        </Button>
                      </>
                    ) : (
                      <Button
                        size="xs"
                        variant="secondary"
                        className="text-cyan-500"
                        title="Track this POI on your HUD"
                        onClick={async () => {
                          await api.trackWaypoint(wp.id, true, false);
                          onRefresh();
                        }}
                      >
                        <Crosshair className="h-3 w-3" />
                        Track
                      </Button>
                    )}

                    <ColorPicker
                      value={wp.color}
                      size="xs"
                      align="right"
                      isDark={isDark}
                      onChange={async (col) => {
                        if (!col) return;
                        await api.updateWaypoint(wp.id, { color: col });
                        onRefresh();
                      }}
                    />

                    <Select
                      value={wp.priority}
                      className="h-6 text-[11px] px-1.5"
                      onChange={async (e) => {
                        await api.updateWaypoint(wp.id, {
                          priority: e.target.value as WaypointPriority,
                        });
                        onRefresh();
                      }}
                    >
                      {WAYPOINT_PRIORITIES.map((pr) => (
                        <option key={pr} value={pr}>
                          {pr}
                        </option>
                      ))}
                    </Select>

                    <Button
                      size="xs"
                      variant="ghost"
                      disabled={!teamEnabled}
                      title={
                        teamEnabled
                          ? "Broadcast POI to your Firebase team room"
                          : "Enable Team Sync to broadcast POIs"
                      }
                      onClick={async () => {
                        await api.broadcastWaypoint(wp.id);
                        onRefresh();
                      }}
                    >
                      <Radio className="h-3.5 w-3.5 text-cyan-500" />
                    </Button>

                    {!isEditing && (
                      <Button
                        size="xs"
                        variant="ghost"
                        title="Rename / Edit Notes"
                        onClick={() => {
                          setEditingId(wp.id);
                          setEditName(wp.name);
                          setEditNotes(wp.notes ?? "");
                        }}
                      >
                        <Pencil className="h-3 w-3" />
                      </Button>
                    )}

                    <Button
                      size="xs"
                      variant="ghost"
                      title="Delete POI"
                      className="hover:text-red-500"
                      onClick={async () => {
                        await api.deleteWaypoint(wp.id);
                        onRefresh();
                      }}
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </Button>
                  </div>
                </div>

                {!isEditing && wp.notes && (
                  <p className="mt-1.5 text-[11px] text-[var(--text-muted)] pl-4">
                    {wp.notes}
                  </p>
                )}
              </div>
            );
          })
        )}
      </div>
    </div>
  );
};
