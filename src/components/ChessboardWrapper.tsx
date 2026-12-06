import { useEffect, useRef, useState } from 'react';
import { Button, Group, Modal, Stack, Text } from '@mantine/core';
import { Chessground } from '@lichess-org/chessground';
import type { Api } from '@lichess-org/chessground/api';
import type { Config } from '@lichess-org/chessground/config';
import type { DrawShape } from '@lichess-org/chessground/draw';
import type { Key } from '@lichess-org/chessground/types';

import '@lichess-org/chessground/assets/chessground.base.css';
import '@lichess-org/chessground/assets/chessground.brown.css';
import '@lichess-org/chessground/assets/chessground.cburnett.css';

interface ChessboardWrapperProps {
  fen: string;
  turn: 'white' | 'black';
  legalDests: Record<string, string[]>;
  promotionUcis: string[];
  isCheck: boolean;
  isGameOver: boolean;
  lastMove: [string, string] | null;
  orientation: 'white' | 'black';
  playableColor: 'white' | 'black' | 'both' | null;
  boardTheme: string;
  showCoordinates: boolean;
  hintOrig?: string | null;
  hintDest?: string | null;
  onAttemptMove: (orig: string, dest: string, promo?: string) => void;
}

export function ChessboardWrapper({
  fen,
  turn,
  legalDests,
  promotionUcis,
  isCheck,
  isGameOver,
  lastMove,
  orientation,
  playableColor,
  boardTheme,
  showCoordinates,
  hintOrig,
  hintDest,
  onAttemptMove,
}: ChessboardWrapperProps) {
  const slotRef = useRef<HTMLDivElement | null>(null);
  const containerRef = useRef<HTMLDivElement | null>(null);
  const apiRef = useRef<Api | null>(null);
  const latestMoveCb = useRef(onAttemptMove);
  const latestPromosRef = useRef(promotionUcis);
  latestMoveCb.current = onAttemptMove;
  latestPromosRef.current = promotionUcis;

  const [boardSize, setBoardSize] = useState<number>(560);
  const [pendingPromo, setPendingPromo] = useState<{ orig: string; dest: string } | null>(null);

  useEffect(() => {
    const slot = slotRef.current;
    if (!slot) return;
    const measure = () => {
      const rect = slot.getBoundingClientRect();
      const raw = Math.min(rect.width, rect.height);
      if (raw > 120) {
        const snapped = Math.max(240, Math.floor((raw - 8) / 8) * 8);
        setBoardSize(snapped);
      }
    };
    measure();
    const ro = new ResizeObserver(() => {
      measure();
      apiRef.current?.redrawAll();
    });
    ro.observe(slot);
    return () => ro.disconnect();
  }, []);

  useEffect(() => {
    if (!containerRef.current) return;
    const api = Chessground(containerRef.current, {
      fen,
      orientation,
      coordinates: showCoordinates,
      animation: { enabled: true, duration: 160 },
      highlight: { lastMove: true, check: true },
      drawable: {
        enabled: true,
        visible: true,
      },
      movable: {
        free: false,
        color: undefined,
        showDests: true,
        events: {
          after: (orig, dest) => {
            const needsPromo = latestPromosRef.current.some((u) =>
              u.startsWith(`${orig}${dest}`)
            );
            if (needsPromo) {
              setPendingPromo({ orig, dest });
            } else {
              latestMoveCb.current(orig, dest);
            }
          },
        },
      },
    });
    apiRef.current = api;
    return () => {
      api.destroy();
      apiRef.current = null;
    };
  }, []);

  useEffect(() => {
    apiRef.current?.redrawAll();
  }, [boardSize]);

  useEffect(() => {
    const api = apiRef.current;
    if (!api) return;

    const dests = new Map<Key, Key[]>();
    if (!isGameOver && playableColor) {
      for (const [orig, list] of Object.entries(legalDests)) {
        dests.set(orig as Key, list as Key[]);
      }
    }

    const movableColor: 'white' | 'black' | undefined =
      isGameOver || !playableColor
        ? undefined
        : playableColor === 'both'
          ? turn
          : playableColor === turn
            ? turn
            : undefined;

    const autoShapes: DrawShape[] = [];
    if (hintOrig) {
      autoShapes.push({
        orig: hintOrig as Key,
        brush: 'yellow',
      });
    }
    if (hintOrig && hintDest) {
      autoShapes.push({
        orig: hintDest as Key,
        brush: 'green',
      });
      autoShapes.push({
        orig: hintOrig as Key,
        dest: hintDest as Key,
        brush: 'green',
      });
    }

    const cfg: Config = {
      fen,
      orientation,
      coordinates: showCoordinates,
      turnColor: turn,
      check: isCheck,
      lastMove: lastMove ? [lastMove[0] as Key, lastMove[1] as Key] : undefined,
      movable: {
        free: false,
        color: movableColor,
        dests,
        showDests: true,
      },
      drawable: {
        autoShapes,
      },
    };
    api.set(cfg);
  }, [
    fen,
    turn,
    legalDests,
    isCheck,
    isGameOver,
    lastMove,
    orientation,
    playableColor,
    showCoordinates,
    hintOrig,
    hintDest,
  ]);

  const themeClass =
    boardTheme === 'blue'
      ? 'board-theme-blue'
      : boardTheme === 'green'
        ? 'board-theme-green'
        : '';

  const choosePromo = (piece: string) => {
    if (!pendingPromo) return;
    const { orig, dest } = pendingPromo;
    setPendingPromo(null);
    latestMoveCb.current(orig, dest, piece);
  };

  return (
    <>
      <div
        ref={slotRef}
        style={{
          flex: '1 1 auto',
          width: '100%',
          height: '100%',
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          minWidth: 0,
          minHeight: 0,
        }}
      >
        <div
          className={themeClass}
          style={{
            width: boardSize,
            height: boardSize,
            flexShrink: 0,
            position: 'relative',
          }}
        >
          <div ref={containerRef} style={{ width: boardSize, height: boardSize }} />
        </div>
      </div>

      <Modal
        opened={pendingPromo !== null}
        onClose={() => setPendingPromo(null)}
        title="Choose Promotion Piece"
        centered
        size="sm"
      >
        <Stack gap="sm">
          <Text size="sm" c="dimmed">
            Select a piece to promote your pawn on {pendingPromo?.dest}:
          </Text>
          <Group grow>
            <Button variant="light" onClick={() => choosePromo('q')}>
              Queen
            </Button>
            <Button variant="light" onClick={() => choosePromo('r')}>
              Rook
            </Button>
            <Button variant="light" onClick={() => choosePromo('b')}>
              Bishop
            </Button>
            <Button variant="light" onClick={() => choosePromo('n')}>
              Knight
            </Button>
          </Group>
        </Stack>
      </Modal>
    </>
  );
}
