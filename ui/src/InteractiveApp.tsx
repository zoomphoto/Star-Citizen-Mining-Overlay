import React, { useCallback, useEffect, useRef, useState } from "react";
import {
  Check,
  Compass,
  Crosshair,
  ExternalLink,
  FileText,
  Pencil,
  Plus,
  Radio,
  RefreshCw,
  Search,
  Star,
  Trash2,
  UserCheck,
  Users,
  X,
} from "lucide-react";
import { api } from "./api";
import {
  OVERLAY_COLORS,
  WAYPOINT_PRIORITIES,
  formatBracketedHandle,
  isValidHandle,
  type AttributeTarget,
  type DossierOrgBoxDto,
  type InteractiveSnapshotDto,
  type OverlayColor,
  type RosterCardDto,
  type WaypointPriority,
} from "./types";
import {
  Button,
  ColorPicker,
  Select,
  TextInput,
  Toggle,
  colorHex,
} from "./components/ui";

type InteractiveView = "dossier" | "waypoints";

type ContextMenuState =
  | { kind: "player"; x: number; y: number; handle: string; isListed: boolean }
  | { kind: "org"; x: number; y: number; sid: string; isListed: boolean }
  | { kind: "rule"; x: number; y: number; target: AttributeTarget; label: string }
  | null;

export const InteractiveApp: React.FC = () => {
  const [view, setView] = useState<InteractiveView>("dossier");
  const [searchQuery, setSearchQuery] = useState("");
  const [selectedHandle, setSelectedHandle] = useState<string | null>(null);
  const [snapshot, setSnapshot] = useState<InteractiveSnapshotDto | null>(null);

  // Dossier notes local draft (auto-saves smoothly)
  const [noteDraft, setNoteDraft] = useState("");
  const noteHandleRef = useRef<string | null>(null);
  const saveTimerRef = useRef<number | null>(null);

  // Waypoints quick-create / broadcast state
  const [newPoiName, setNewPoiName] = useState("");
  const [newPoiColor, setNewPoiColor] = useState<OverlayColor>("Cyan");
  const [newPoiPriority, setNewPoiPriority] = useState<WaypointPriority>("High");
  const [newPoiBroadcast, setNewPoiBroadcast] = useState(true);
  const [editingPoiId, setEditingPoiId] = useState<string | null>(null);
  const [editingPoiName, setEditingPoiName] = useState("");
  const poiNameInputRef = useRef<HTMLInputElement>(null);

  // Custom right-click context menu
  const [ctxMenu, setCtxMenu] = useState<ContextMenuState>(null);

  // Force dark class on interactive overlay (always dark translucent over Star Citizen)
  useEffect(() => {
    document.documentElement.classList.add("dark");
  }, []);

  const fetchSnapshot = useCallback(
    async (q = searchQuery, sel = selectedHandle) => {
      try {
        const data = await api.getInteractiveSnapshot(q, sel);
        setSnapshot(data);

        // Auto-select first roster player if nothing is selected yet
        if (!sel && data.roster.length > 0) {
          const first = data.roster[0].handle;
          setSelectedHandle(first);
          api.inspectCitizen(first, false);
        }

        // Sync note draft only when inspected handle changes
        if (data.dossier) {
          const h = data.dossier.handle;
          if (
            !noteHandleRef.current ||
            noteHandleRef.current.toLowerCase() !== h.toLowerCase()
          ) {
            noteHandleRef.current = h;
            setNoteDraft(data.dossier.note_text);
          }
        }
      } catch (err) {
        console.error("Failed fetching interactive snapshot:", err);
      }
    },
    [searchQuery, selectedHandle]
  );

  // Listen to backend state-changed & interactive-opened events
  useEffect(() => {
    fetchSnapshot();

    let unlistenState: (() => void) | null = null;
    let unlistenOpened: (() => void) | null = null;

    api.onStateChanged(() => fetchSnapshot()).then((fn) => {
      unlistenState = fn;
    });

    api
      .onInteractiveOpened((payload) => {
        if (payload.focus_poi) {
          setView("waypoints");
          window.setTimeout(() => poiNameInputRef.current?.focus(), 60);
        }
        fetchSnapshot();
      })
      .then((fn) => {
        unlistenOpened = fn;
      });

    const interval = window.setInterval(() => {
      if (!document.hidden) {
        fetchSnapshot();
      }
    }, 600);

    return () => {
      unlistenState?.();
      unlistenOpened?.();
      window.clearInterval(interval);
    };
  }, [fetchSnapshot]);

  // Global Esc closes context menu first, otherwise closes interactive overlay
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        if (ctxMenu) {
          setCtxMenu(null);
          return;
        }
        if (editingPoiId) {
          setEditingPoiId(null);
          return;
        }
        e.preventDefault();
        api.closeInteractive();
      }
    };
    const onClickOutside = () => {
      if (ctxMenu) setCtxMenu(null);
    };
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("mousedown", onClickOutside);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("mousedown", onClickOutside);
    };
  }, [ctxMenu, editingPoiId]);

  const selectCitizen = (handle: string, forceFetch = false) => {
    const clean = handle.trim();
    if (!clean) return;
    setSelectedHandle(clean);
    api.inspectCitizen(clean, forceFetch);
    fetchSnapshot(searchQuery, clean);
  };

  const handleNoteChange = (nextText: string) => {
    setNoteDraft(nextText);
    const dossier = snapshot?.dossier;
    if (!dossier) return;
    if (saveTimerRef.current) window.clearTimeout(saveTimerRef.current);
    saveTimerRef.current = window.setTimeout(() => {
      api.saveDossierNote(dossier.handle, dossier.citizen_record, nextText);
    }, 180);
  };

  const openOrgContextMenu = (e: React.MouseEvent, obox: DossierOrgBoxDto) => {
    e.preventDefault();
    e.stopPropagation();
    const x = Math.min(e.clientX, window.innerWidth - 220);
    const y = Math.min(e.clientY, window.innerHeight - 360);
    if (obox.sid) {
      setCtxMenu({
        kind: "org",
        x,
        y,
        sid: obox.sid,
        isListed: obox.is_listed_org,
      });
    } else if (obox.rule_target) {
      setCtxMenu({
        kind: "rule",
        x,
        y,
        target: obox.rule_target,
        label: obox.rule_display_name ?? obox.title,
      });
    }
  };

  const openRosterContextMenu = (e: React.MouseEvent, entry: RosterCardDto) => {
    e.preventDefault();
    e.stopPropagation();
    const x = Math.min(e.clientX, window.innerWidth - 220);
    const y = Math.min(e.clientY, window.innerHeight - 360);
    setCtxMenu({
      kind: "player",
      x,
      y,
      handle: entry.handle,
      isListed: entry.is_listed_player,
    });
  };

  const handleSavePoi = async () => {
    await api.saveCurrentWaypoint(
      newPoiName.trim() || null,
      newPoiColor,
      newPoiPriority,
      Boolean(snapshot?.team_enabled && newPoiBroadcast)
    );
    setNewPoiName("");
    fetchSnapshot();
  };

  const trimmedQuery = searchQuery.trim();
  const canLookupQuery = isValidHandle(trimmedQuery);
  const dossier = snapshot?.dossier ?? null;
  const roster = snapshot?.roster ?? [];
  const recentRoster = roster.filter((r) => r.recent);
  const earlierRoster = roster.filter((r) => !r.recent);
  const wpCount = snapshot?.waypoints.length ?? 0;
  const trackedCount = snapshot?.tracked_waypoint_ids.length ?? 0;

  return (
    <div className="flex h-full w-full flex-col bg-zinc-950/84 backdrop-blur-md text-zinc-100 p-5 overflow-hidden">
      {/* Top Raycast-style Command Header */}
      <header className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-white/10 bg-zinc-900/90 px-4 py-2.5 shadow-2xl mb-4 shrink-0">
        <div className="flex items-center gap-3">
          <span className="text-xs font-semibold uppercase tracking-widest text-cyan-400">
            SC Interactive Overlay
          </span>
          <div className="h-4 w-px bg-white/10" />
          <div className="inline-flex items-center rounded-lg bg-zinc-950/80 p-0.5 border border-white/8">
            <button
              type="button"
              onClick={() => setView("dossier")}
              className={`inline-flex items-center gap-1.5 rounded-md px-3 py-1 text-xs font-medium transition-colors cursor-pointer ${
                view === "dossier"
                  ? "bg-zinc-800 text-zinc-100 shadow-xs"
                  : "text-zinc-400 hover:text-zinc-200"
              }`}
            >
              <UserCheck className="h-3.5 w-3.5 text-cyan-400" />
              Citizen Dossier
            </button>
            <button
              type="button"
              onClick={() => setView("waypoints")}
              className={`inline-flex items-center gap-1.5 rounded-md px-3 py-1 text-xs font-medium transition-colors cursor-pointer ${
                view === "waypoints"
                  ? "bg-zinc-800 text-zinc-100 shadow-xs"
                  : "text-zinc-400 hover:text-zinc-200"
              }`}
            >
              <Compass className="h-3.5 w-3.5 text-cyan-400" />
              POIs / Beacons
              <span className="rounded-full bg-zinc-800 px-1.5 py-0.2 font-mono-tabular text-[10px] text-zinc-300">
                {wpCount}
              </span>
            </button>
          </div>
        </div>

        <div className="flex items-center gap-3">
          {snapshot && (
            <span className="hidden lg:inline text-[11px] font-mono-tabular text-zinc-400">
              Esc / {snapshot.hotkeys.interactive} closes •{" "}
              {snapshot.hotkeys.save_poi} quick POI •{" "}
              {snapshot.hotkeys.broadcast_poi} broadcast
            </span>
          )}
          <Button
            variant="secondary"
            size="xs"
            onClick={() => api.closeInteractive()}
          >
            <X className="h-3.5 w-3.5" />
            Close (Esc)
          </Button>
        </div>
      </header>

      {/* Main Content */}
      {view === "waypoints" ? (
        <div className="flex flex-1 min-h-0 flex-col rounded-xl border border-white/10 bg-zinc-900/92 p-4 shadow-2xl overflow-hidden">
          {/* Header + Live Position Fix + Team Status */}
          <div className="flex flex-wrap items-center justify-between gap-2 pb-3 border-b border-white/8 shrink-0">
            <div className="flex flex-wrap items-center gap-3">
              <h2 className="text-xs font-semibold uppercase tracking-wider text-cyan-400">
                Saved POIs &amp; Team Broadcast
              </h2>
              {snapshot?.position_fix.has_any ? (
                <span className="inline-flex items-center gap-1.5 text-xs text-emerald-400">
                  <span className="h-2 w-2 rounded-full bg-emerald-400" />
                  {snapshot.position_fix.zone_locked
                    ? `Zone Lock [${snapshot.position_fix.zone_label}]`
                    : "Live Fix"}
                  :{" "}
                  <span className="font-mono-tabular text-zinc-200">
                    {snapshot.position_fix.x_km?.toFixed(1)},{" "}
                    {snapshot.position_fix.y_km?.toFixed(1)},{" "}
                    {snapshot.position_fix.z_km?.toFixed(1)} km
                  </span>
                </span>
              ) : (
                <span className="text-xs text-zinc-400">
                  Waiting for r_DisplayInfo 2/3 or /showlocation
                </span>
              )}
            </div>

            <span
              className={`text-xs font-medium ${
                snapshot?.team_connected ? "text-emerald-400" : "text-zinc-400"
              }`}
            >
              {snapshot?.team_status_label ?? "Team Sync Off"}
            </span>
          </div>

          {/* Quick POI Create / Broadcast Form */}
          <div className="flex flex-wrap items-center justify-between gap-2 py-3 border-b border-white/8 shrink-0">
            <div className="flex flex-wrap items-center gap-2">
              <TextInput
                ref={poiNameInputRef}
                value={newPoiName}
                onChange={(e) => setNewPoiName(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") handleSavePoi();
                }}
                placeholder="POI Name (e.g. Quant Rock 42%)…"
                className="w-60"
              />
              <ColorPicker
                value={newPoiColor}
                isDark
                onChange={(c) => c && setNewPoiColor(c)}
              />
              <Select
                value={newPoiPriority}
                onChange={(e) =>
                  setNewPoiPriority(e.target.value as WaypointPriority)
                }
              >
                {WAYPOINT_PRIORITIES.map((pr) => (
                  <option key={pr} value={pr}>
                    Prio: {pr}
                  </option>
                ))}
              </Select>

              {snapshot?.team_enabled && (
                <Toggle
                  checked={newPoiBroadcast}
                  onChange={setNewPoiBroadcast}
                  label="Broadcast"
                />
              )}

              <Button variant="primary" onClick={handleSavePoi}>
                {snapshot?.team_enabled && newPoiBroadcast ? (
                  <>
                    <Radio className="h-3.5 w-3.5" />
                    Save &amp; Broadcast
                  </>
                ) : (
                  <>
                    <Plus className="h-3.5 w-3.5" />
                    Save Current Position
                  </>
                )}
              </Button>
            </div>

            {trackedCount > 0 && (
              <Button
                variant="secondary"
                size="xs"
                onClick={async () => {
                  await api.untrackAllWaypoints();
                  fetchSnapshot();
                }}
              >
                <X className="h-3 w-3" />
                Unload All ({trackedCount})
              </Button>
            )}
          </div>

          {/* Saved POIs List */}
          <div className="flex-1 min-h-0 overflow-y-auto pt-3 flex flex-col gap-2">
            {!snapshot || snapshot.waypoints.length === 0 ? (
              <div className="flex flex-col items-center justify-center py-16 text-zinc-400 text-xs">
                No POIs saved yet. Save your current location above or press{" "}
                {snapshot?.hotkeys.save_poi ?? "Alt+Shift+P"} in flight.
              </div>
            ) : (
              snapshot.waypoints.map((item) => {
                const wp = item.waypoint;
                const hex = colorHex(wp.color, true);
                const isEditing = editingPoiId === wp.id;

                return (
                  <div
                    key={wp.id}
                    className="flex flex-wrap items-center justify-between gap-2 rounded-lg border bg-zinc-950/70 px-3.5 py-2.5"
                    style={{
                      borderColor: item.is_tracked
                        ? `${hex}${item.is_primary ? "cc" : "77"}`
                        : "rgba(255,255,255,0.08)",
                    }}
                  >
                    {isEditing ? (
                      <div className="flex items-center gap-2">
                        <TextInput
                          value={editingPoiName}
                          onChange={(e) => setEditingPoiName(e.target.value)}
                          onKeyDown={async (e) => {
                            if (e.key === "Enter") {
                              await api.updateWaypoint(wp.id, {
                                name: editingPoiName,
                              });
                              setEditingPoiId(null);
                              fetchSnapshot();
                            }
                          }}
                          className="w-56"
                          autoFocus
                        />
                        <Button
                          size="xs"
                          variant="primary"
                          onClick={async () => {
                            await api.updateWaypoint(wp.id, {
                              name: editingPoiName,
                            });
                            setEditingPoiId(null);
                            fetchSnapshot();
                          }}
                        >
                          Save
                        </Button>
                        <Button
                          size="xs"
                          variant="ghost"
                          onClick={() => setEditingPoiId(null)}
                        >
                          Cancel
                        </Button>
                      </div>
                    ) : (
                      <div className="flex flex-wrap items-center gap-2 min-w-0">
                        {wp.priority !== "Normal" && (
                          <span
                            className={`rounded px-1.5 py-0.5 text-[10px] font-semibold uppercase ${
                              wp.priority === "High"
                                ? "bg-red-500/20 text-red-400"
                                : "bg-zinc-800 text-zinc-400"
                            }`}
                          >
                            {wp.priority}
                          </span>
                        )}
                        <span
                          className="h-2.5 w-2.5 rounded-full shrink-0"
                          style={{ backgroundColor: hex }}
                        />
                        <span
                          className="text-sm font-semibold"
                          style={{ color: hex }}
                        >
                          {wp.name}
                        </span>
                        {wp.created_by && (
                          <span className="inline-flex items-center gap-1 rounded bg-cyan-500/15 px-1.5 py-0.5 text-[10px] text-cyan-400">
                            <Radio className="h-2.5 w-2.5" />
                            {wp.created_by}
                          </span>
                        )}
                        {item.distance_formatted && (
                          <span
                            className={`font-mono-tabular text-xs font-semibold ${
                              item.distance_zone_locked
                                ? "text-emerald-400"
                                : "text-zinc-200"
                            }`}
                          >
                            {item.distance_formatted}
                          </span>
                        )}
                        {wp.local_zone ? (
                          <span className="rounded bg-cyan-500/12 px-1.5 py-0.5 text-[10px] font-mono-tabular text-cyan-400">
                            ZONE: {wp.local_zone}
                          </span>
                        ) : wp.zone ? (
                          <span className="rounded bg-zinc-800 px-1.5 py-0.5 text-[10px] text-zinc-400">
                            {wp.zone}
                          </span>
                        ) : null}
                      </div>
                    )}

                    <div className="flex items-center gap-1.5 shrink-0">
                      {item.is_tracked ? (
                        <>
                          {!item.is_primary && (
                            <Button
                              size="xs"
                              variant="ghost"
                              title="Promote to Primary"
                              onClick={async () => {
                                await api.trackWaypoint(wp.id, true, true);
                                fetchSnapshot();
                              }}
                            >
                              <Star className="h-3 w-3" />
                            </Button>
                          )}
                          <Button
                            size="xs"
                            variant="secondary"
                            className="text-emerald-400 border-emerald-500/35"
                            onClick={async () => {
                              await api.trackWaypoint(wp.id, false, false);
                              fetchSnapshot();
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
                          className="text-cyan-400"
                          onClick={async () => {
                            await api.trackWaypoint(wp.id, true, false);
                            fetchSnapshot();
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
                        isDark
                        onChange={async (c) => {
                          if (!c) return;
                          await api.updateWaypoint(wp.id, { color: c });
                          fetchSnapshot();
                        }}
                      />

                      <Select
                        value={wp.priority}
                        className="h-6 text-[11px] px-1.5"
                        onChange={async (e) => {
                          await api.updateWaypoint(wp.id, {
                            priority: e.target.value as WaypointPriority,
                          });
                          fetchSnapshot();
                        }}
                      >
                        {WAYPOINT_PRIORITIES.map((pr) => (
                          <option key={pr} value={pr}>
                            {pr}
                          </option>
                        ))}
                      </Select>

                      {snapshot.team_enabled && (
                        <Button
                          size="xs"
                          variant="ghost"
                          title="Broadcast POI to team room"
                          onClick={async () => {
                            await api.broadcastWaypoint(wp.id);
                            fetchSnapshot();
                          }}
                        >
                          <Radio className="h-3.5 w-3.5 text-cyan-400" />
                        </Button>
                      )}

                      {!isEditing && (
                        <Button
                          size="xs"
                          variant="ghost"
                          onClick={() => {
                            setEditingPoiId(wp.id);
                            setEditingPoiName(wp.name);
                          }}
                        >
                          <Pencil className="h-3 w-3" />
                        </Button>
                      )}

                      <Button
                        size="xs"
                        variant="ghost"
                        className="hover:text-red-400"
                        onClick={async () => {
                          await api.deleteWaypoint(wp.id);
                          fetchSnapshot();
                        }}
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </Button>
                    </div>
                  </div>
                );
              })
            )}
          </div>
        </div>
      ) : (
        /* 3-Column Interactive Citizen Dossier */
        <div className="grid flex-1 min-h-0 grid-cols-[260px_1fr_290px] gap-4 overflow-hidden">
          {/* Column 1: Search Citizens */}
          <section className="flex flex-col rounded-xl border border-white/10 bg-zinc-900/90 p-3.5 shadow-2xl min-h-0">
            <h2 className="text-[11px] font-semibold uppercase tracking-wider text-zinc-400 mb-2">
              Search Citizens
            </h2>
            <div className="relative">
              <Search className="h-3.5 w-3.5 text-zinc-400 absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
              <TextInput
                value={searchQuery}
                onChange={(e) => {
                  const next = e.target.value;
                  setSearchQuery(next);
                  fetchSnapshot(next, selectedHandle);
                }}
                onKeyDown={(e) => {
                  if (e.key === "Enter" && canLookupQuery) {
                    selectCitizen(trimmedQuery, true);
                  }
                }}
                placeholder="Type handle (e.g. Niteb1rd)…"
                className="w-full pl-8"
              />
            </div>

            {canLookupQuery && (
              <Button
                variant="secondary"
                className="mt-2 w-full justify-start text-cyan-400 border-cyan-500/30"
                onClick={() => selectCitizen(trimmedQuery, true)}
              >
                <Search className="h-3.5 w-3.5" />
                Lookup &ldquo;{trimmedQuery}&rdquo; on RSI
              </Button>
            )}

            <div className="my-3 h-px bg-white/8" />

            <div className="flex-1 min-h-0 overflow-y-auto flex flex-col gap-0.5">
              {!snapshot || snapshot.suggestions.length === 0 ? (
                <p className="text-xs text-zinc-500 px-1 py-2">
                  Type any Star Citizen handle above to inspect or take notes.
                </p>
              ) : (
                snapshot.suggestions.map((sug) => {
                  const isSel =
                    selectedHandle?.toLowerCase() === sug.handle.toLowerCase();
                  return (
                    <button
                      key={`${sug.handle}-${sug.source}`}
                      type="button"
                      onClick={() => selectCitizen(sug.handle, false)}
                      className={`flex w-full items-center justify-between gap-2 rounded-md px-2.5 py-1.5 text-xs transition-colors cursor-pointer ${
                        isSel
                          ? "bg-cyan-500/15 text-cyan-300 font-medium"
                          : "text-zinc-300 hover:bg-white/6"
                      }`}
                    >
                      <span className="truncate font-mono-tabular">
                        {sug.handle}
                      </span>
                      <span className="rounded bg-zinc-800 px-1.5 py-0.5 text-[10px] text-zinc-400 shrink-0">
                        {sug.source}
                      </span>
                    </button>
                  );
                })
              )}
            </div>
          </section>

          {/* Column 2: Center Citizen Dossier & Notes */}
          <section className="flex flex-col rounded-xl border border-white/10 bg-zinc-900/92 p-4 shadow-2xl min-h-0 overflow-hidden">
            {!dossier ? (
              <div className="flex flex-1 flex-col items-center justify-center text-center px-6">
                <Users className="h-10 w-10 text-zinc-600 mb-3" />
                <h3 className="text-sm font-semibold text-zinc-300">
                  No Citizen Selected
                </h3>
                <p className="text-xs text-zinc-500 mt-1 max-w-sm">
                  Click a player in the Session Roster on the right, or search any
                  Star Citizen handle on the left.
                </p>
              </div>
            ) : (
              <div className="flex flex-1 flex-col min-h-0 overflow-hidden">
                {/* Citizen Header */}
                <div className="flex flex-wrap items-start justify-between gap-3 pb-3 border-b border-white/8 shrink-0">
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-baseline gap-2.5">
                      <h2
                        className="font-mono-tabular text-xl font-bold tracking-tight"
                        style={{ color: colorHex(dossier.color, true) }}
                      >
                        {formatBracketedHandle(dossier.handle, dossier.match_kind)}
                      </h2>
                      {dossier.moniker && (
                        <span className="text-xs text-zinc-400">
                          &ldquo;{dossier.moniker}&rdquo;
                        </span>
                      )}
                      <span className="font-mono-tabular text-xs text-zinc-500">
                        UEE {dossier.citizen_record ? `#${dossier.citizen_record}` : "No Record"}
                      </span>
                    </div>
                    <div
                      className="text-xs font-medium mt-1"
                      style={{ color: colorHex(dossier.color, true) }}
                    >
                      Classification: {dossier.classification} • {dossier.color}
                    </div>
                  </div>

                  <div className="flex flex-wrap items-center gap-1.5 shrink-0">
                    <ColorPicker
                      value={dossier.is_listed_player ? dossier.color : null}
                      allowOff={dossier.is_listed_player}
                      isDark
                      align="right"
                      onChange={async (col) => {
                        if (col) {
                          await api.updatePlayerColor(dossier.handle, col);
                        } else {
                          await api.removePlayer(dossier.handle);
                        }
                        fetchSnapshot();
                      }}
                    />
                    <Button
                      size="sm"
                      variant="secondary"
                      title="Re-fetch RSI Citizen & Org profile"
                      onClick={() => selectCitizen(dossier.handle, true)}
                    >
                      <RefreshCw className="h-3.5 w-3.5" />
                      Refresh
                    </Button>
                    <Button
                      size="sm"
                      variant="secondary"
                      onClick={() =>
                        api.openExternalUrl(
                          `https://robertsspaceindustries.com/en/citizens/${dossier.handle}`
                        )
                      }
                    >
                      RSI Profile
                      <ExternalLink className="h-3 w-3" />
                    </Button>
                  </div>
                </div>

                {/* Organizations 2-Column Grid */}
                <div className="py-3 border-b border-white/8 shrink-0">
                  <div className="flex items-center justify-between mb-2">
                    <span className="text-[11px] font-semibold uppercase tracking-wider text-zinc-400">
                      Organizations{" "}
                      <span className="font-normal text-zinc-500">
                        (right-click any card to assign color)
                      </span>
                    </span>
                  </div>
                  <div className="grid grid-cols-1 xl:grid-cols-2 gap-2 max-h-56 overflow-y-auto pr-0.5">
                    {dossier.org_boxes.map((obox, idx) => {
                      const accentHex = colorHex(dossier.color, true);
                      const meta = [
                        obox.archetype,
                        obox.primary,
                        obox.secondary,
                      ].filter(Boolean);
                      return (
                        <div
                          key={`${obox.title}-${idx}`}
                          onContextMenu={(e) => openOrgContextMenu(e, obox)}
                          className="rounded-lg border bg-zinc-950/70 px-3 py-2 transition-colors hover:bg-zinc-950 cursor-context-menu"
                          style={{
                            borderColor: obox.is_deciding
                              ? `${accentHex}aa`
                              : "rgba(255,255,255,0.08)",
                          }}
                        >
                          <div
                            className="text-xs font-semibold truncate"
                            style={{
                              color: obox.is_deciding ? accentHex : "#eceef2",
                            }}
                          >
                            {obox.title}
                          </div>
                          {obox.full_name && (
                            <div className="text-xs text-zinc-300 truncate mt-0.5">
                              {obox.full_name}
                            </div>
                          )}
                          {meta.length > 0 && (
                            <div className="text-[11px] text-zinc-500 truncate mt-0.5">
                              {meta.join(" • ")}
                            </div>
                          )}
                        </div>
                      );
                    })}
                  </div>
                </div>

                {/* Auto-Saving Dossier Notes */}
                <div className="flex flex-1 flex-col min-h-0 pt-3">
                  <div className="flex items-center justify-between mb-1.5 shrink-0">
                    <span className="text-[11px] font-semibold uppercase tracking-wider text-zinc-400">
                      Dossier Notes
                    </span>
                    <span className="font-mono-tabular text-[11px] text-zinc-500">
                      {noteDraft.length}/4000 • Auto-saved
                    </span>
                  </div>
                  <textarea
                    value={noteDraft}
                    maxLength={4000}
                    onChange={(e) => handleNoteChange(e.target.value)}
                    placeholder="Write persistent intelligence notes for this citizen (first line appears on the live HUD side panel; linked across handle renames via UEE Citizen Record #)…"
                    className="flex-1 min-h-[110px] w-full resize-none rounded-lg border border-white/10 bg-zinc-950/80 p-3 text-xs text-zinc-100 placeholder:text-zinc-500 focus:border-cyan-500/60 focus:outline-none focus:ring-2 focus:ring-cyan-500/15"
                  />
                </div>
              </div>
            )}
          </section>

          {/* Column 3: Live & Session Roster */}
          <section className="flex flex-col rounded-xl border border-white/10 bg-zinc-900/90 p-3.5 shadow-2xl min-h-0">
            <div className="flex items-center justify-between mb-2 shrink-0">
              <h2 className="text-[11px] font-semibold uppercase tracking-wider text-zinc-400">
                Session Roster
              </h2>
              <span className="font-mono-tabular text-[11px] text-zinc-500">
                {roster.length} seen
              </span>
            </div>

            <div className="flex-1 min-h-0 overflow-y-auto flex flex-col gap-3">
              {roster.length === 0 ? (
                <p className="text-xs text-zinc-500 leading-relaxed py-4">
                  No confirmed nameplates in this session yet. Look at players in
                  Star Citizen (Borderless mode) to populate live contacts here.
                </p>
              ) : (
                <>
                  {recentRoster.length > 0 && (
                    <div className="flex flex-col gap-1.5">
                      <span className="text-[10px] font-semibold uppercase tracking-wider text-cyan-400">
                        Recent (Last 5 Min)
                      </span>
                      {recentRoster.map((entry) => (
                        <RosterCard
                          key={entry.handle}
                          entry={entry}
                          selected={
                            selectedHandle?.toLowerCase() ===
                            entry.handle.toLowerCase()
                          }
                          onSelect={() => selectCitizen(entry.handle, false)}
                          onContextMenu={(e) => openRosterContextMenu(e, entry)}
                        />
                      ))}
                    </div>
                  )}

                  {earlierRoster.length > 0 && (
                    <div className="flex flex-col gap-1.5">
                      <span className="text-[10px] font-semibold uppercase tracking-wider text-zinc-500">
                        Earlier This Session
                      </span>
                      {earlierRoster.map((entry) => (
                        <RosterCard
                          key={entry.handle}
                          entry={entry}
                          selected={
                            selectedHandle?.toLowerCase() ===
                            entry.handle.toLowerCase()
                          }
                          onSelect={() => selectCitizen(entry.handle, false)}
                          onContextMenu={(e) => openRosterContextMenu(e, entry)}
                        />
                      ))}
                    </div>
                  )}
                </>
              )}
            </div>
          </section>
        </div>
      )}

      {/* Custom Right-Click Context Menu */}
      {ctxMenu && (
        <div
          style={{ left: ctxMenu.x, top: ctxMenu.y }}
          onMouseDown={(e) => e.stopPropagation()}
          className="fixed z-50 w-52 rounded-lg border border-white/15 bg-zinc-900/98 p-1.5 shadow-2xl backdrop-blur-md"
        >
          <div className="px-2 py-1 text-[11px] font-semibold text-zinc-300 border-b border-white/8 mb-1 truncate">
            {ctxMenu.kind === "player"
              ? `Player: ${ctxMenu.handle}`
              : ctxMenu.kind === "org"
              ? `Org [${ctxMenu.sid}]`
              : `Rule: ${ctxMenu.label}`}
          </div>

          {OVERLAY_COLORS.map((col) => {
            const hex = colorHex(col, true);
            return (
              <button
                key={col}
                type="button"
                onClick={async () => {
                  if (ctxMenu.kind === "player") {
                    await api.updatePlayerColor(ctxMenu.handle, col);
                  } else if (ctxMenu.kind === "org") {
                    await api.updateOrgColor(ctxMenu.sid, col);
                  } else {
                    await api.setAttributeRule(
                      ctxMenu.target.kind,
                      ctxMenu.target.value,
                      col
                    );
                  }
                  setCtxMenu(null);
                  fetchSnapshot();
                }}
                className="flex w-full items-center gap-2 rounded-md px-2 py-1 text-xs hover:bg-white/8 cursor-pointer"
              >
                <span
                  className="h-2.5 w-2.5 rounded-full"
                  style={{ backgroundColor: hex }}
                />
                <span style={{ color: hex }}>Set {col}</span>
              </button>
            );
          })}

          {ctxMenu.kind === "player" && ctxMenu.isListed && (
            <>
              <div className="my-1 h-px bg-white/8" />
              <button
                type="button"
                onClick={async () => {
                  await api.removePlayer(ctxMenu.handle);
                  setCtxMenu(null);
                  fetchSnapshot();
                }}
                className="flex w-full items-center gap-2 rounded-md px-2 py-1 text-xs text-red-400 hover:bg-red-500/15 cursor-pointer"
              >
                Remove from Player List
              </button>
            </>
          )}

          {ctxMenu.kind === "org" && ctxMenu.isListed && (
            <>
              <div className="my-1 h-px bg-white/8" />
              <button
                type="button"
                onClick={async () => {
                  await api.removeOrg(ctxMenu.sid);
                  setCtxMenu(null);
                  fetchSnapshot();
                }}
                className="flex w-full items-center gap-2 rounded-md px-2 py-1 text-xs text-red-400 hover:bg-red-500/15 cursor-pointer"
              >
                Remove [{ctxMenu.sid}] from Org List
              </button>
            </>
          )}

          {ctxMenu.kind === "rule" && (
            <>
              <div className="my-1 h-px bg-white/8" />
              <button
                type="button"
                onClick={async () => {
                  await api.setAttributeRule(
                    ctxMenu.target.kind,
                    ctxMenu.target.value,
                    null
                  );
                  setCtxMenu(null);
                  fetchSnapshot();
                }}
                className="flex w-full items-center gap-2 rounded-md px-2 py-1 text-xs text-red-400 hover:bg-red-500/15 cursor-pointer"
              >
                Disable Rule
              </button>
            </>
          )}

          {(ctxMenu.kind === "player" || ctxMenu.kind === "org") && (
            <>
              <div className="my-1 h-px bg-white/8" />
              <button
                type="button"
                onClick={() => {
                  const url =
                    ctxMenu.kind === "player"
                      ? `https://robertsspaceindustries.com/en/citizens/${ctxMenu.handle}`
                      : `https://robertsspaceindustries.com/en/orgs/${ctxMenu.sid}`;
                  api.openExternalUrl(url);
                  setCtxMenu(null);
                }}
                className="flex w-full items-center justify-between rounded-md px-2 py-1 text-xs text-zinc-300 hover:bg-white/8 cursor-pointer"
              >
                <span>
                  Open RSI {ctxMenu.kind === "player" ? "Citizen" : "Org"} Page
                </span>
                <ExternalLink className="h-3 w-3" />
              </button>
            </>
          )}
        </div>
      )}
    </div>
  );
};

const RosterCard: React.FC<{
  entry: RosterCardDto;
  selected: boolean;
  onSelect: () => void;
  onContextMenu: (e: React.MouseEvent) => void;
}> = ({ entry, selected, onSelect, onContextMenu }) => {
  const hex = colorHex(entry.color, true);
  return (
    <button
      type="button"
      onClick={onSelect}
      onContextMenu={onContextMenu}
      className="flex w-full items-center justify-between gap-2 rounded-lg border px-2.5 py-2 text-left transition-colors cursor-pointer"
      style={{
        backgroundColor: selected ? `${hex}22` : "rgba(24,24,27,0.75)",
        borderColor: selected ? `${hex}aa` : "rgba(255,255,255,0.08)",
      }}
    >
      <div className="flex items-center gap-1.5 min-w-0">
        <span
          className="font-mono-tabular text-xs font-semibold truncate"
          style={{ color: hex }}
        >
          {formatBracketedHandle(entry.handle, entry.match_kind)}
        </span>
        {entry.has_note && (
          <FileText className="h-3 w-3 text-cyan-400 shrink-0" />
        )}
      </div>
      <span className="text-[11px] text-zinc-400 truncate max-w-[90px] shrink-0">
        {entry.main_org_label}
      </span>
    </button>
  );
};
