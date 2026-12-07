import { useEffect, useRef, useState } from 'react';
import {
  ActionIcon,
  Alert,
  Badge,
  Box,
  Button,
  Divider,
  Group,
  Modal,
  NumberInput,
  Paper,
  ScrollArea,
  SegmentedControl,
  Select,
  Stack,
  Text,
  TextInput,
  Tooltip,
} from '@mantine/core';
import {
  IconArrowBackUp,
  IconArrowLeft,
  IconArrowsLeftRight,
  IconChevronLeft,
  IconChevronRight,
  IconChevronsLeft,
  IconChevronsRight,
  IconCpu,
  IconFlag,
  IconRefresh,
  IconRepeat,
  IconSettings,
  IconShare,
  IconSquare,
  IconUser,
} from '@tabler/icons-react';
import { api } from '../api';
import { ChessboardWrapper } from '../components/ChessboardWrapper';
import { ClockControls, ClockStrip, type ClockColor } from '../components/ChessClock';
import { ShareGameModal } from '../components/ShareGameModal';
import type {
  AppRoute,
  AppSettings,
  BoardStatePayload,
  CustomMoveDecision,
  EngineStatus,
  Platform,
  PlayMode,
  ProfileRecord,
} from '../types';

interface PlayPageProps {
  settings: AppSettings;
  engineStatus: EngineStatus | null;
  activeProfile: ProfileRecord | null;
  hasActiveModel: boolean;
  onNavigate: (route: AppRoute) => void;
  onUpdateSettings: (next: AppSettings) => Promise<void>;
  onRefreshEngine: () => Promise<void>;
  onProfileSwitchedOrCreated: () => Promise<void>;
}

type SideControl = 'human' | 'engine';
type EngineKind = 'custom_stockfish' | 'stockfish';

export function PlayPage({
  settings,
  engineStatus,
  activeProfile,
  hasActiveModel,
  onNavigate,
  onUpdateSettings,
  onRefreshEngine,
  onProfileSwitchedOrCreated,
}: PlayPageProps) {
  const [whiteControl, setWhiteControl] = useState<SideControl>('human');
  const [blackControl, setBlackControl] = useState<SideControl>(
    engineStatus?.found ? 'engine' : 'human'
  );
  const [engineKind, setEngineKind] = useState<EngineKind>(
    hasActiveModel ? 'custom_stockfish' : 'stockfish'
  );
  const [orientation, setOrientation] = useState<'white' | 'black'>('white');

  const [boardState, setBoardState] = useState<BoardStatePayload | null>(null);
  const [uciMoves, setUciMoves] = useState<string[]>([]);
  const [viewPly, setViewPly] = useState<number | null>(null);
  const [previewState, setPreviewState] = useState<BoardStatePayload | null>(null);

  const [thinking, setThinking] = useState(false);
  const [playError, setPlayError] = useState<string | null>(null);
  const [lastDecision, setLastDecision] = useState<CustomMoveDecision | null>(null);
  const [lastSfNote, setLastSfNote] = useState<string | null>(null);
  const [savedFlag, setSavedFlag] = useState(false);

  const [profiles, setProfiles] = useState<ProfileRecord[]>([]);
  const [customTargetProfileId, setCustomTargetProfileId] = useState<number | null>(
    activeProfile?.id ?? null
  );
  const [otherModalOpen, setOtherModalOpen] = useState(false);
  const [otherPlatform, setOtherPlatform] = useState<Platform>('lichess');
  const [otherUsername, setOtherUsername] = useState('');
  const [syncingOther, setSyncingOther] = useState(false);
  const [otherErr, setOtherErr] = useState<string | null>(null);

  const [clockMinutes, setClockMinutes] = useState(5);
  const [clockIncrement, setClockIncrement] = useState(0);
  const [whiteMs, setWhiteMs] = useState(5 * 60_000);
  const [blackMs, setBlackMs] = useState(5 * 60_000);
  const [clockActive, setClockActive] = useState<ClockColor | null>(null);
  const [clockExpired, setClockExpired] = useState<ClockColor | null>(null);
  const [startingGame, setStartingGame] = useState(false);
  const [shareOpen, setShareOpen] = useState(false);

  const gameSessionRef = useRef(0);
  const clockLastTickRef = useRef(0);
  const clockStartedRef = useRef(false);
  const clockExpiredRef = useRef<ClockColor | null>(null);
  const timeoutSubmittedRef = useRef(false);

  const refreshProfiles = async () => {
    try {
      const profs = await api.listProfiles();
      setProfiles(profs);
      if (customTargetProfileId === null && profs.length > 0) {
        setCustomTargetProfileId(activeProfile?.id ?? profs[0].id);
      }
    } catch {
      // ignore
    }
  };

  useEffect(() => {
    api.getBoardState([]).then(setBoardState).catch((e) => setPlayError(String(e)));
    void refreshProfiles();
  }, []);

  useEffect(() => {
    if (activeProfile && customTargetProfileId === null) {
      setCustomTargetProfileId(activeProfile.id);
    }
  }, [activeProfile]);

  const effectiveMode: PlayMode =
    whiteControl === 'human' && blackControl === 'human'
      ? 'two_player'
      : engineKind;

  const humanSide: 'white' | 'black' | 'both' | null =
    whiteControl === 'human' && blackControl === 'human'
      ? 'both'
      : whiteControl === 'human'
        ? 'white'
        : blackControl === 'human'
          ? 'black'
          : null;

  const resetClock = (startImmediately = false) => {
    const initialMs = Math.max(1, Math.round(clockMinutes)) * 60_000;
    setWhiteMs(initialMs);
    setBlackMs(initialMs);
    setClockActive(startImmediately ? 'white' : null);
    setClockExpired(null);
    clockStartedRef.current = startImmediately;
    clockExpiredRef.current = null;
    timeoutSubmittedRef.current = false;
  };

  const ensureClockStarted = (turn: ClockColor) => {
    if (clockStartedRef.current || clockExpiredRef.current) return;
    clockStartedRef.current = true;
    setClockActive(turn);
  };

  const applyClockAfterMove = (mover: ClockColor) => {
    if (clockExpiredRef.current) return;
    const incrementMs = Math.max(0, Math.round(clockIncrement)) * 1000;
    if (mover === 'white') {
      setWhiteMs((prev) => prev + incrementMs);
    } else {
      setBlackMs((prev) => prev + incrementMs);
    }
    clockStartedRef.current = true;
    setClockActive(mover === 'white' ? 'black' : 'white');
  };

  useEffect(() => {
    if (!clockActive || clockExpired) return;
    clockLastTickRef.current = performance.now();
    const interval = window.setInterval(() => {
      const now = performance.now();
      const elapsed = now - clockLastTickRef.current;
      clockLastTickRef.current = now;
      if (clockActive === 'white') {
        setWhiteMs((prev) => Math.max(0, prev - elapsed));
      } else {
        setBlackMs((prev) => Math.max(0, prev - elapsed));
      }
    }, 100);
    return () => window.clearInterval(interval);
  }, [clockActive, clockExpired]);

  useEffect(() => {
    if (!clockActive) return;
    const remaining = clockActive === 'white' ? whiteMs : blackMs;
    if (remaining > 0) return;
    const expired = clockActive;
    const sessionId = gameSessionRef.current;
    clockExpiredRef.current = expired;
    setClockExpired(expired);
    setClockActive(null);
    setViewPly(null);
    void api.stopEngineSearch().catch(() => {});
    if (!timeoutSubmittedRef.current) {
      timeoutSubmittedRef.current = true;
      api
        .getBoardState(uciMoves, null, expired)
        .then((next) => {
          if (gameSessionRef.current !== sessionId) return;
          setUciMoves(next.move_history_uci);
          setBoardState(next);
        })
        .catch((err) => setPlayError(String(err)));
    }
  }, [clockActive, whiteMs, blackMs, uciMoves]);

  useEffect(() => {
    if (boardState?.is_game_over) {
      setClockActive(null);
    }
  }, [boardState?.is_game_over]);

  // Fetch preview state whenever stepping backward in move history
  useEffect(() => {
    if (viewPly === null) {
      setPreviewState(null);
      return;
    }
    let cancelled = false;
    const slice = uciMoves.slice(0, viewPly);
    api
      .getBoardState(slice)
      .then((next) => {
        if (!cancelled) setPreviewState(next);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [viewPly, uciMoves]);

  // Save finished game once
  useEffect(() => {
    if (!boardState || !boardState.is_game_over || savedFlag) return;
    setSavedFlag(true);
    api
      .saveLocalGame({
        mode: effectiveMode,
        profileId: effectiveMode === 'custom_stockfish' ? customTargetProfileId : activeProfile?.id ?? null,
        modelId: null,
        playerColor: humanSide === 'both' ? null : humanSide,
        result: boardState.result,
        ecoCode: boardState.opening?.eco ?? null,
        openingName: boardState.opening?.name ?? null,
        pgnText: boardState.pgn_text,
      })
      .catch(() => {});
  }, [boardState, savedFlag]);

  // Trigger engine move when an Engine-controlled side is to move
  useEffect(() => {
    if (!boardState || boardState.is_game_over || thinking || clockExpired || startingGame) {
      return;
    }
    const turnControl = boardState.turn === 'white' ? whiteControl : blackControl;
    if (turnControl !== 'engine') return;
    if (!engineStatus?.found) return;

    const targetPid = customTargetProfileId ?? activeProfile?.id ?? null;
    if (engineKind === 'custom_stockfish' && !targetPid) return;

    const sessionId = gameSessionRef.current;
    const mover = boardState.turn;
    ensureClockStarted(mover);
    let cancelled = false;

    (async () => {
      setThinking(true);
      setPlayError(null);
      try {
        if (engineKind === 'stockfish') {
          const resp = await api.enginePlayMove(boardState.move_history_uci);
          if (cancelled || gameSessionRef.current !== sessionId || clockExpiredRef.current) {
            return;
          }
          setUciMoves(resp.board_state.move_history_uci);
          setBoardState(resp.board_state);
          setViewPly(null);
          setLastSfNote(`Stockfish depth ${resp.depth} · eval ${(resp.score_cp / 100).toFixed(2)}`);
        } else if (targetPid) {
          const resp = await api.customEnginePlayMove(boardState.move_history_uci, targetPid);
          if (cancelled || gameSessionRef.current !== sessionId || clockExpiredRef.current) {
            return;
          }
          setUciMoves(resp.board_state.move_history_uci);
          setBoardState(resp.board_state);
          setViewPly(null);
          setLastDecision(resp.decision);
        }
        applyClockAfterMove(mover);
      } catch (err) {
        if (
          !cancelled &&
          gameSessionRef.current === sessionId &&
          !clockExpiredRef.current
        ) {
          setPlayError(String(err));
          await onRefreshEngine();
        }
      } finally {
        if (!cancelled) setThinking(false);
      }
    })();

    return () => {
      cancelled = true;
    };
  }, [
    boardState,
    whiteControl,
    blackControl,
    engineKind,
    customTargetProfileId,
    engineStatus?.found,
    clockExpired,
    startingGame,
  ]);

  const engineAvailable = Boolean(engineStatus?.found);
  const customAvailable = engineAvailable && (hasActiveModel || profiles.length > 0);

  const startNewGame = async (
    nextWhite: SideControl = whiteControl,
    nextBlack: SideControl = blackControl
  ) => {
    gameSessionRef.current += 1;
    setStartingGame(true);
    setThinking(false);
    setPlayError(null);
    setLastDecision(null);
    setLastSfNote(null);
    setSavedFlag(false);
    setViewPly(null);
    setPreviewState(null);
    setUciMoves([]);
    resetClock(true);

    if (nextWhite === 'human' && nextBlack === 'engine') {
      setOrientation('white');
    } else if (nextWhite === 'engine' && nextBlack === 'human') {
      setOrientation('black');
    }
    if (nextWhite === 'engine' || nextBlack === 'engine') {
      await api.stopEngineSearch().catch(() => {});
      await api.newEngineGame().catch(() => {});
    }
    try {
      const fresh = await api.getBoardState([]);
      setStartingGame(false);
      setBoardState(fresh);
    } catch (err) {
      setStartingGame(false);
      setPlayError(String(err));
    }
  };

  const handleSwapSides = () => {
    const nextW = blackControl;
    const nextB = whiteControl;
    setWhiteControl(nextW);
    setBlackControl(nextB);
    void startNewGame(nextW, nextB);
  };

  const handleAttemptMove = async (orig: string, dest: string, promo?: string) => {
    if (
      !boardState ||
      boardState.is_game_over ||
      thinking ||
      viewPly !== null ||
      clockExpired !== null ||
      startingGame
    ) {
      return;
    }
    const mover = boardState.turn;
    const sessionId = gameSessionRef.current;
    ensureClockStarted(mover);
    try {
      setPlayError(null);
      const next = await api.tryPlayerMove(uciMoves, orig, dest, promo);
      if (gameSessionRef.current !== sessionId || clockExpiredRef.current) return;
      setUciMoves(next.move_history_uci);
      setBoardState(next);
      applyClockAfterMove(mover);
    } catch (err) {
      if (gameSessionRef.current !== sessionId || clockExpiredRef.current) return;
      setPlayError(String(err));
      const synced = await api.getBoardState(uciMoves);
      if (gameSessionRef.current === sessionId && !clockExpiredRef.current) {
        setBoardState(synced);
      }
    }
  };

  const handleUndo2P = async () => {
    if (effectiveMode !== 'two_player' || uciMoves.length === 0) return;
    const trimmed = uciMoves.slice(0, -1);
    setUciMoves(trimmed);
    setViewPly(null);
    setSavedFlag(false);
    const next = await api.getBoardState(trimmed);
    if (clockStartedRef.current && !clockExpiredRef.current) {
      setClockActive(next.turn);
    }
    setBoardState(next);
  };

  const handleResign = async () => {
    if (!boardState || boardState.is_game_over) return;
    const resigner =
      humanSide === 'white' || humanSide === 'black' ? humanSide : boardState.turn;
    const next = await api.getBoardState(uciMoves, resigner);
    setBoardState(next);
  };

  const handleSyncOtherUser = async () => {
    const trimmed = otherUsername.trim();
    if (!trimmed) return;
    setSyncingOther(true);
    setOtherErr(null);
    try {
      const res = await api.startSyncAndTrain(otherPlatform, trimmed, false);
      await onProfileSwitchedOrCreated();
      await refreshProfiles();
      setCustomTargetProfileId(res.profile.id);
      setEngineKind('custom_stockfish');
      setOtherModalOpen(false);
      setOtherUsername('');
      await startNewGame(whiteControl, blackControl);
    } catch (err) {
      setOtherErr(String(err));
    } finally {
      setSyncingOther(false);
    }
  };

  const displayState = previewState ?? boardState;
  const playableColor: 'white' | 'black' | 'both' | null =
    !boardState ||
    boardState.is_game_over ||
    thinking ||
    viewPly !== null ||
    clockExpired !== null ||
    startingGame
      ? null
      : (boardState.turn === 'white' ? whiteControl : blackControl) === 'human'
        ? boardState.turn
        : null;

  const movePairs: { num: number; white: string; whitePly: number; black?: string; blackPly?: number }[] = [];
  if (boardState) {
    for (let i = 0; i < boardState.move_history_san.length; i += 2) {
      movePairs.push({
        num: i / 2 + 1,
        white: boardState.move_history_san[i],
        whitePly: i + 1,
        black: boardState.move_history_san[i + 1],
        blackPly: boardState.move_history_san[i + 1] ? i + 2 : undefined,
      });
    }
  }

  const totalPlies = uciMoves.length;
  const activePly = viewPly ?? totalPlies;

  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
      if (event.ctrlKey || event.metaKey || event.altKey) return;
      const target = event.target;
      if (
        target instanceof HTMLElement &&
        target.closest(
          'input, textarea, select, [contenteditable="true"], [role="listbox"], [role="menu"]'
        )
      ) {
        return;
      }
      if (shareOpen || otherModalOpen || document.querySelector('[role="dialog"]')) return;

      if (event.key === 'ArrowLeft') {
        if (totalPlies === 0) return;
        event.preventDefault();
        setViewPly((prev) => {
          const current = prev ?? totalPlies;
          return current <= 0 ? prev : current - 1;
        });
      } else {
        if (viewPly === null) return;
        event.preventDefault();
        setViewPly((prev) => {
          if (prev === null) return null;
          const next = prev + 1;
          return next >= totalPlies ? null : next;
        });
      }
    };

    window.addEventListener('keydown', handleKeyDown, true);
    return () => window.removeEventListener('keydown', handleKeyDown, true);
  }, [totalPlies, viewPly, shareOpen, otherModalOpen]);

  return (
    <Box
      style={{
        display: 'flex',
        gap: 20,
        alignItems: 'stretch',
        height: 'calc(100vh - 40px)',
        overflow: 'hidden',
      }}
    >
      {/* Left: Full-Scale Chessboard + Side Action Strip */}
      <Box
        style={{
          flex: '1 1 auto',
          height: '100%',
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          gap: 10,
          minWidth: 0,
          minHeight: 0,
        }}
      >
        {displayState ? (
          <ChessboardWrapper
            fen={displayState.fen}
            turn={displayState.turn}
            legalDests={displayState.legal_dests}
            promotionUcis={displayState.promotion_ucis}
            isCheck={displayState.is_check}
            isGameOver={displayState.is_game_over}
            lastMove={displayState.last_move}
            orientation={orientation}
            playableColor={playableColor}
            boardTheme={settings.board_theme}
            showCoordinates={settings.show_coordinates}
            onAttemptMove={handleAttemptMove}
          />
        ) : (
          <Paper bg="#181d28" radius="md" style={{ width: 640, height: 640 }} />
        )}

        {/* Compact Vertical Board Toolbar matching Image 3 */}
        <Paper
          p={6}
          radius="md"
          bg="#181d28"
          style={{ border: '1px solid #262f42', alignSelf: 'center' }}
        >
          <Stack gap={8}>
            <Tooltip label="Back to Home" position="right">
              <ActionIcon variant="subtle" color="gray" onClick={() => onNavigate('home')}>
                <IconArrowLeft size={18} />
              </ActionIcon>
            </Tooltip>
            <Tooltip label="Flip Board" position="right">
              <ActionIcon
                variant="subtle"
                color="gray"
                onClick={() => setOrientation((o) => (o === 'white' ? 'black' : 'white'))}
              >
                <IconRepeat size={18} />
              </ActionIcon>
            </Tooltip>
            <Tooltip label="Share / export game" position="right">
              <ActionIcon
                variant="subtle"
                color="gray"
                disabled={!boardState}
                onClick={() => setShareOpen(true)}
              >
                <IconShare size={18} />
              </ActionIcon>
            </Tooltip>
            {effectiveMode === 'two_player' && (
              <Tooltip label="Undo Last Move (2 Player)" position="right">
                <ActionIcon
                  variant="subtle"
                  color="gray"
                  disabled={uciMoves.length === 0 || Boolean(boardState?.is_game_over)}
                  onClick={handleUndo2P}
                >
                  <IconArrowBackUp size={18} />
                </ActionIcon>
              </Tooltip>
            )}
            <Tooltip label="Resign" position="right">
              <ActionIcon
                variant="subtle"
                color="red"
                disabled={
                  Boolean(boardState?.is_game_over) ||
                  uciMoves.length === 0 ||
                  clockExpired !== null
                }
                onClick={handleResign}
              >
                <IconFlag size={18} />
              </ActionIcon>
            </Tooltip>
            {thinking && (
              <Tooltip label="Stop Engine Search" position="right">
                <ActionIcon
                  variant="filled"
                  color="orange"
                  onClick={() => api.stopEngineSearch()}
                >
                  <IconSquare size={16} />
                </ActionIcon>
              </Tooltip>
            )}
            <Tooltip label="Settings" position="right">
              <ActionIcon variant="subtle" color="gray" onClick={() => onNavigate('settings')}>
                <IconSettings size={18} />
              </ActionIcon>
            </Tooltip>
          </Stack>
        </Paper>
      </Box>

      {/* Right Column: Clock, Setup, Opening, and Move List */}
      <Stack gap="md" style={{ width: 450, minWidth: 370, height: '100%' }}>
        <ClockStrip
          whiteMs={whiteMs}
          blackMs={blackMs}
          active={clockActive}
          expired={clockExpired}
          incrementSeconds={clockIncrement}
          gameOver={Boolean(boardState?.is_game_over)}
        />

        {/* Side-by-side White vs Black Setup Card */}
        <Paper p="md" radius="md" bg="#181d28" style={{ border: '1px solid #262f42' }}>
          <Stack gap="sm">
            <Group justify="space-between" align="center">
              <Text fw={700} size="sm" style={{ flex: 1, textAlign: 'center' }}>
                White
              </Text>
              <Tooltip label="Swap sides">
                <ActionIcon variant="subtle" color="gray" onClick={handleSwapSides}>
                  <IconArrowsLeftRight size={16} />
                </ActionIcon>
              </Tooltip>
              <Text fw={700} size="sm" style={{ flex: 1, textAlign: 'center' }}>
                Black
              </Text>
            </Group>

            <Group grow gap="md" align="flex-start">
              {/* White Column */}
              <Stack gap="xs">
                <SegmentedControl
                  size="xs"
                  value={whiteControl}
                  onChange={(v) => {
                    const next = v as SideControl;
                    if (next === 'engine' && !engineAvailable) return;
                    setWhiteControl(next);
                    void startNewGame(next, blackControl);
                  }}
                  data={[
                    {
                      label: (
                        <Group gap={4} justify="center">
                          <IconUser size={13} />
                          <span>Human</span>
                        </Group>
                      ),
                      value: 'human',
                    },
                    {
                      label: (
                        <Group gap={4} justify="center">
                          <IconCpu size={13} />
                          <span>Engine</span>
                        </Group>
                      ),
                      value: 'engine',
                      disabled: !engineAvailable,
                    },
                  ]}
                />
                {whiteControl === 'human' ? (
                  <Paper p={7} bg="#131722" style={{ border: '1px solid #232a3b', borderRadius: 6 }}>
                    <Text size="xs" ta="center" c="dimmed">
                      Player
                    </Text>
                  </Paper>
                ) : (
                  <Select
                    size="xs"
                    value={engineKind}
                    onChange={(v) => v && setEngineKind(v as EngineKind)}
                    data={[
                      {
                        value: 'custom_stockfish',
                        label: 'Custom Stockfish',
                        disabled: !customAvailable,
                      },
                      { value: 'stockfish', label: 'Stockfish 19' },
                    ]}
                  />
                )}
              </Stack>

              {/* Black Column */}
              <Stack gap="xs">
                <SegmentedControl
                  size="xs"
                  value={blackControl}
                  onChange={(v) => {
                    const next = v as SideControl;
                    if (next === 'engine' && !engineAvailable) return;
                    setBlackControl(next);
                    void startNewGame(whiteControl, next);
                  }}
                  data={[
                    {
                      label: (
                        <Group gap={4} justify="center">
                          <IconUser size={13} />
                          <span>Human</span>
                        </Group>
                      ),
                      value: 'human',
                    },
                    {
                      label: (
                        <Group gap={4} justify="center">
                          <IconCpu size={13} />
                          <span>Engine</span>
                        </Group>
                      ),
                      value: 'engine',
                      disabled: !engineAvailable,
                    },
                  ]}
                />
                {blackControl === 'human' ? (
                  <Paper p={7} bg="#131722" style={{ border: '1px solid #232a3b', borderRadius: 6 }}>
                    <Text size="xs" ta="center" c="dimmed">
                      Player
                    </Text>
                  </Paper>
                ) : (
                  <Select
                    size="xs"
                    value={engineKind}
                    onChange={(v) => v && setEngineKind(v as EngineKind)}
                    data={[
                      {
                        value: 'custom_stockfish',
                        label: 'Custom Stockfish',
                        disabled: !customAvailable,
                      },
                      { value: 'stockfish', label: 'Stockfish 19' },
                    ]}
                  />
                )}
              </Stack>
            </Group>

            {/* Quick Mode / Depth / Profile controls */}
            {(whiteControl === 'engine' || blackControl === 'engine') && (
              <>
                <Divider color="#242c3e" />
                <Group gap="xs" align="flex-end">
                  <NumberInput
                    label="Depth (plies)"
                    size="xs"
                    w={105}
                    min={1}
                    max={99}
                    value={settings.engine_depth}
                    onChange={(v) => {
                      if (typeof v === 'number') {
                        void onUpdateSettings({ ...settings, engine_depth: v });
                      }
                    }}
                  />
                  {engineKind === 'custom_stockfish' ? (
                    <>
                      <Select
                        label="Imitate profile"
                        size="xs"
                        style={{ flex: 1 }}
                        value={customTargetProfileId ? String(customTargetProfileId) : null}
                        onChange={(v) => {
                          if (v) {
                            setCustomTargetProfileId(Number(v));
                            void startNewGame(whiteControl, blackControl);
                          }
                        }}
                        data={profiles.map((p) => ({
                          value: String(p.id),
                          label: `${p.username} (${p.tier})`,
                        }))}
                      />
                      <Button
                        size="xs"
                        variant="light"
                        onClick={() => setOtherModalOpen(true)}
                      >
                        Other user
                      </Button>
                    </>
                  ) : (
                    <Text size="xs" c="dimmed" pb={6}>
                      Strength:{' '}
                      <strong>
                        {settings.limit_strength ? `Elo ${settings.uci_elo}` : 'Full Strength'}
                      </strong>
                    </Text>
                  )}
                </Group>
              </>
            )}

            {!engineAvailable && (
              <Alert color="yellow" variant="light" py={6}>
                <Group justify="space-between">
                  <Text size="xs">
                    Stockfish not found in <code>stockfish/</code>. 2 Player is active.
                  </Text>
                  <Button
                    size="xs"
                    variant="subtle"
                    leftSection={<IconRefresh size={12} />}
                    onClick={onRefreshEngine}
                  >
                    Scan
                  </Button>
                </Group>
              </Alert>
            )}

            <Divider color="#242c3e" />
            <ClockControls
              minutes={clockMinutes}
              increment={clockIncrement}
              onMinutesChange={setClockMinutes}
              onIncrementChange={setClockIncrement}
              onReset={() => resetClock()}
            />

            <Button
              fullWidth
              color="blue"
              variant="light"
              onClick={() => startNewGame()}
            >
              Start game
            </Button>
          </Stack>
        </Paper>

        {/* Opening + Move List + History Navigation (matching Image 3 bottom right) */}
        <Paper
          p="md"
          radius="md"
          bg="#181d28"
          style={{
            border: '1px solid #262f42',
            flex: 1,
            display: 'flex',
            flexDirection: 'column',
            minHeight: 0,
          }}
        >
          <Group justify="space-between" mb="xs">
            <Group gap="xs" style={{ flex: 1, minWidth: 0 }}>
              <Badge color="blue" variant="light">
                {displayState?.opening?.eco || '—'}
              </Badge>
              <Text size="sm" fw={600} lineClamp={1}>
                {displayState?.opening?.name || 'Starting Position'}
              </Text>
            </Group>
            {boardState?.is_game_over ? (
              <Badge color="green" variant="filled">
                {boardState.result} · {boardState.termination_reason}
              </Badge>
            ) : thinking ? (
              <Badge color="yellow" variant="light">
                Thinking...
              </Badge>
            ) : null}
          </Group>

          {lastDecision && engineKind === 'custom_stockfish' && (
            <Alert color="blue" variant="light" py={6} mb="xs">
              <Text size="xs">
                Custom move <code>{lastDecision.chosen_uci}</code> (best{' '}
                <code>{lastDecision.engine_best_uci}</code>, Δ{lastDecision.centipawn_loss} cp,{' '}
                {(lastDecision.style_probability * 100).toFixed(0)}% style)
              </Text>
            </Alert>
          )}

          {lastSfNote && engineKind === 'stockfish' && (
            <Text size="xs" c="dimmed" mb="xs">
              {lastSfNote}
            </Text>
          )}

          {playError && (
            <Alert color="red" variant="light" py={6} mb="xs">
              <Text size="xs">{playError}</Text>
            </Alert>
          )}

          <ScrollArea style={{ flex: 1 }}>
            {movePairs.length === 0 ? (
              <Text size="xs" c="dimmed">
                Make a move on the board or click Start game.
              </Text>
            ) : (
              <Stack gap={4}>
                {movePairs.map((pair) => (
                  <Group key={pair.num} gap="xs" fz="xs">
                    <Text c="dimmed" w={28}>
                      {pair.num}.
                    </Text>
                    <span
                      className={`move-chip ${activePly === pair.whitePly ? 'active' : ''}`}
                      onClick={() =>
                        setViewPly(pair.whitePly === totalPlies ? null : pair.whitePly)
                      }
                    >
                      {pair.white}
                    </span>
                    {pair.black && pair.blackPly !== undefined && (
                      <span
                        className={`move-chip ${activePly === pair.blackPly ? 'active' : ''}`}
                        onClick={() =>
                          setViewPly(pair.blackPly === totalPlies ? null : pair.blackPly!)
                        }
                      >
                        {pair.black}
                      </span>
                    )}
                  </Group>
                ))}
              </Stack>
            )}
          </ScrollArea>

          {/* Move navigation bar matching Image 3 bottom-right */}
          <Group grow gap="xs" mt="sm">
            <Button
              size="xs"
              variant="default"
              disabled={totalPlies === 0 || activePly === 0}
              onClick={() => setViewPly(0)}
            >
              <IconChevronsLeft size={16} />
            </Button>
            <Button
              size="xs"
              variant="default"
              disabled={totalPlies === 0 || activePly === 0}
              onClick={() => setViewPly(Math.max(0, activePly - 1))}
            >
              <IconChevronLeft size={16} />
            </Button>
            <Button
              size="xs"
              variant="default"
              disabled={viewPly === null}
              onClick={() => {
                if (viewPly === null) return;
                const next = viewPly + 1;
                setViewPly(next >= totalPlies ? null : next);
              }}
            >
              <IconChevronRight size={16} />
            </Button>
            <Button
              size="xs"
              variant="default"
              disabled={viewPly === null}
              onClick={() => setViewPly(null)}
            >
              <IconChevronsRight size={16} />
            </Button>
          </Group>
        </Paper>
      </Stack>

      <Modal
        opened={otherModalOpen}
        onClose={() => !syncingOther && setOtherModalOpen(false)}
        title="Learn From Another Player"
        centered
      >
        <Stack gap="sm">
          <Text size="xs" c="dimmed">
            Download a public Lichess or Chess.com player&apos;s games and train a separate behavioral model
            to play against their style.
          </Text>
          <SegmentedControl
            value={otherPlatform}
            onChange={(v) => setOtherPlatform(v as Platform)}
            data={[
              { label: 'Lichess', value: 'lichess' },
              { label: 'Chess.com', value: 'chesscom' },
            ]}
          />
          <TextInput
            label="Username"
            placeholder="e.g. Hikaru or DrNykterstein"
            value={otherUsername}
            onChange={(e) => setOtherUsername(e.currentTarget.value)}
          />
          {otherErr && (
            <Alert color="red" variant="light">
              <Text size="xs">{otherErr}</Text>
            </Alert>
          )}
          <Button loading={syncingOther} onClick={handleSyncOtherUser}>
            Download & Train Profile
          </Button>
        </Stack>
      </Modal>

      <ShareGameModal
        opened={shareOpen}
        onClose={() => setShareOpen(false)}
        pgn={boardState?.pgn_text ?? ''}
        fen={displayState?.fen ?? ''}
      />
    </Box>
  );
}
