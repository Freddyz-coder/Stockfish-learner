import { useEffect, useState } from 'react';
import {
  Alert,
  Badge,
  Box,
  Button,
  Group,
  Paper,
  Select,
  Stack,
  Text,
  TextInput,
  Title,
} from '@mantine/core';
import {
  IconArrowLeft,
  IconArrowRight,
  IconBulb,
  IconCheck,
  IconFolderOpen,
  IconRefresh,
  IconRotate,
} from '@tabler/icons-react';
import { open } from '@tauri-apps/plugin-dialog';
import { api } from '../api';
import { ChessboardWrapper } from '../components/ChessboardWrapper';
import type {
  AppRoute,
  AppSettings,
  PuzzleDatabaseStats,
  PuzzleSessionState,
  StoragePaths,
} from '../types';

interface PuzzlePageProps {
  settings: AppSettings;
  paths: StoragePaths;
  onNavigate: (route: AppRoute) => void;
}

const RATING_PRESETS = [
  { value: 'all', label: 'All ELO', min: 0, max: 4000 },
  { value: 'beginner', label: 'Beginner (100–600)', min: 100, max: 600 },
  { value: 'intermediate', label: 'Intermediate (601–1200)', min: 601, max: 1200 },
  { value: 'advanced', label: 'Advanced (1201–1800)', min: 1201, max: 1800 },
  { value: 'master', label: 'Master (1800+)', min: 1801, max: 4000 },
];

export function PuzzlePage({ settings, paths, onNavigate }: PuzzlePageProps) {
  const [stats, setStats] = useState<PuzzleDatabaseStats | null>(null);
  const [session, setSession] = useState<PuzzleSessionState | null>(null);
  const [ratingPreset, setRatingPreset] = useState('all');
  const [themeFilter, setThemeFilter] = useState('');
  const [excludeThemeFilter, setExcludeThemeFilter] = useState('');
  const [orientation, setOrientation] = useState<'white' | 'black'>('white');
  const [feedback, setFeedback] = useState<{ ok: boolean; text: string } | null>(null);
  const [importing, setImporting] = useState(false);
  const [importNote, setImportNote] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [streak, setStreak] = useState(0);

  const preset = RATING_PRESETS.find((r) => r.value === ratingPreset) ?? RATING_PRESETS[0];

  const loadNextPuzzle = async (excludeId: number | null = session?.puzzle_db_id ?? null) => {
    setError(null);
    setFeedback(null);
    try {
      const next = await api.nextPuzzleSession(
        preset.min,
        preset.max,
        themeFilter.trim() || null,
        excludeThemeFilter.trim() || null,
        excludeId
      );
      setSession(next);
      if (next) {
        setOrientation(next.player_color);
      } else {
        setError(
          'No puzzles match the current difficulty and theme filters. Widen the ELO range or clear an exclusion.'
        );
      }
    } catch (err) {
      setError(String(err));
    }
  };

  const scanAndRefresh = async (force = false) => {
    setImporting(true);
    setError(null);
    setImportNote(null);
    try {
      const report = await api.scanPuzzleDatabase(force);
      setStats(report.stats);
      const skipped = report.files_skipped
        .map((s) => `${s.file}: ${s.reason}`)
        .join(' | ');
      if (report.puzzles_added > 0) {
        setImportNote(
          `Extracted and imported ${report.puzzles_added.toLocaleString()} puzzles from ${report.files_processed.join(', ')}.` +
            (skipped ? ` Skipped — ${skipped}` : '')
        );
      } else if (skipped) {
        setImportNote(`No puzzles imported. ${skipped}`);
      } else if (report.stats.total_puzzles === 0) {
        setImportNote(
          `No puzzle files found yet. Place a .zip, .tar.*, .csv.zst, or .pgn archive inside PuzzleDatabase/ and click Scan.`
        );
      }
      if (!session && report.stats.total_puzzles > 0) {
        await loadNextPuzzle(null);
      }
    } catch (err) {
      setError(String(err));
    } finally {
      setImporting(false);
    }
  };

  useEffect(() => {
    void scanAndRefresh(false);
  }, []);

  const handleBrowseArchive = async () => {
    const selected = await open({
      multiple: false,
      directory: false,
      title: 'Select Compressed Puzzle Database (.zip, .tar.*, .zst, .gz, .csv, .pgn)',
    });
    if (typeof selected !== 'string') return;
    setImporting(true);
    setError(null);
    try {
      const report = await api.importPuzzleArchive(selected);
      setStats(report.stats);
      if (report.puzzles_added > 0) {
        setImportNote(
          `Uncompressed and imported ${report.puzzles_added.toLocaleString()} puzzles from ${report.files_processed.join(', ')}.`
        );
      } else {
        const reason = report.files_skipped
          .map((s) => `${s.file}: ${s.reason}`)
          .join(' | ');
        setImportNote(reason ? `No puzzles imported. ${reason}` : 'No puzzles imported from this file.');
      }
      if (report.stats.total_puzzles > 0) {
        await loadNextPuzzle(null);
      }
    } catch (err) {
      setError(String(err));
    } finally {
      setImporting(false);
    }
  };

  const handleAttemptMove = async (orig: string, dest: string, promo?: string) => {
    if (!session || session.solved) return;
    try {
      const res = await api.submitPuzzleMove(
        session.puzzle_db_id,
        session.current_move_idx,
        orig,
        dest,
        promo
      );
      setSession(res.session);
      setFeedback({ ok: res.correct, text: res.message });
      if (res.correct && res.solved) {
        setStreak((s) => s + 1);
        const updated = await api.getPuzzleStats();
        setStats(updated);
      } else if (!res.correct) {
        setStreak(0);
      }
    } catch (err) {
      setError(String(err));
    }
  };

  const handleHint = async () => {
    if (!session || session.solved) return;
    const nextStage = session.hint_stage === 0 ? 1 : 2;
    try {
      const updated = await api.getPuzzleHint(
        session.puzzle_db_id,
        session.current_move_idx,
        nextStage
      );
      setSession(updated);
    } catch (err) {
      setError(String(err));
    }
  };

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
      {/* Left: Full-Scale Puzzle Board */}
      <Box
        style={{
          flex: '1 1 auto',
          height: '100%',
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          minWidth: 0,
          minHeight: 0,
        }}
      >
        {session ? (
          <ChessboardWrapper
            fen={session.fen}
            turn={session.turn}
            legalDests={session.legal_dests}
            promotionUcis={session.promotion_ucis}
            isCheck={session.is_check}
            isGameOver={session.solved}
            lastMove={session.last_move}
            orientation={orientation}
            playableColor={session.solved ? null : session.player_color}
            boardTheme={settings.board_theme}
            showCoordinates={settings.show_coordinates}
            hintOrig={session.hint_orig}
            hintDest={session.hint_dest}
            onAttemptMove={handleAttemptMove}
          />
        ) : (
          <Paper
            p="xl"
            radius="md"
            bg="#181d28"
            style={{
              width: '100%',
              maxWidth: 640,
              aspectRatio: '1 / 1',
              border: '1px solid #262f42',
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
            }}
          >
            <Stack align="center" gap="md" maw={420} ta="center">
              <Title order={3}>No Puzzle Database Loaded Yet</Title>
              <Text size="sm" c="dimmed">
                Drop any compressed puzzle archive (<code>.zip</code>, <code>.tar</code>,{' '}
                <code>.tar.gz</code>, <code>.tar.zst</code>, <code>.csv.zst</code>,{' '}
                <code>.pgn</code>) into:
              </Text>
              <Paper p="xs" bg="#121620" style={{ width: '100%' }}>
                <Text size="xs" style={{ wordBreak: 'break-all' }}>
                  <code>{paths.workspace_puzzle_dir}</code>
                </Text>
              </Paper>
              <Group>
                <Button
                  leftSection={<IconRefresh size={16} />}
                  loading={importing}
                  onClick={() => scanAndRefresh(false)}
                >
                  Scan PuzzleDatabase/
                </Button>
                <Button
                  variant="light"
                  leftSection={<IconFolderOpen size={16} />}
                  loading={importing}
                  onClick={handleBrowseArchive}
                >
                  Browse Archive
                </Button>
              </Group>
            </Stack>
          </Paper>
        )}
      </Box>

      {/* Right Column: Hints, Controls & Database Manager */}
      <Stack gap="md" style={{ width: 420, minWidth: 360, height: '100%', overflowY: 'auto' }}>
        <Group justify="space-between" align="center">
          <Button
            size="xs"
            variant="subtle"
            color="gray"
            leftSection={<IconArrowLeft size={14} />}
            onClick={() => onNavigate('home')}
          >
            Back to Home
          </Button>
          <Badge color="violet" variant="light">
            Streak: {streak}
          </Badge>
        </Group>

        {/* Active Puzzle Status & Two-Stage Hints */}
        {session && (
          <Paper p="md" radius="md" bg="#181d28" style={{ border: '1px solid #262f42' }}>
            <Stack gap="sm">
              <Group justify="space-between">
                <Group gap="xs">
                  <Badge color={session.player_color === 'white' ? 'gray' : 'dark'} variant="filled">
                    {session.player_color === 'white' ? 'White to play' : 'Black to play'}
                  </Badge>
                  <Badge color="blue" variant="light">
                    Rating {session.rating}
                  </Badge>
                </Group>
                <Text size="xs" c="dimmed">
                  #{session.puzzle_id}
                </Text>
              </Group>

              {session.themes.length > 0 && (
                <Group gap={6}>
                  {session.themes.slice(0, 5).map((t) => (
                    <Badge key={t} size="xs" variant="outline" color="gray">
                      {t}
                    </Badge>
                  ))}
                </Group>
              )}

              {feedback && (
                <Alert
                  color={feedback.ok ? 'green' : 'red'}
                  variant="light"
                  icon={feedback.ok ? <IconCheck size={16} /> : undefined}
                  py={8}
                >
                  <Text size="xs" fw={600}>
                    {feedback.text}
                  </Text>
                </Alert>
              )}

              {session.hint_message && (
                <Alert color="yellow" variant="light" icon={<IconBulb size={16} />} py={8}>
                  <Text size="xs" fw={600}>
                    {session.hint_message}
                  </Text>
                </Alert>
              )}

              <Group grow gap="sm">
                <Button
                  color="yellow"
                  variant="light"
                  leftSection={<IconBulb size={16} />}
                  disabled={session.solved}
                  onClick={handleHint}
                >
                  {session.hint_stage === 0
                    ? 'Hint 1'
                    : session.hint_stage === 1
                      ? 'Hint 2'
                      : 'Hint Shown'}
                </Button>

                <Button
                  color={session.solved ? 'green' : 'blue'}
                  rightSection={<IconArrowRight size={16} />}
                  onClick={() => loadNextPuzzle(session.puzzle_db_id)}
                >
                  {session.solved ? 'Next Puzzle' : 'Skip'}
                </Button>
              </Group>

              <Group gap="xs">
                <Button
                  size="xs"
                  variant="default"
                  leftSection={<IconRotate size={14} />}
                  onClick={() => setOrientation((o) => (o === 'white' ? 'black' : 'white'))}
                >
                  Flip Board
                </Button>
              </Group>
            </Stack>
          </Paper>
        )}

        {/* Filters */}
        <Paper p="md" radius="md" bg="#181d28" style={{ border: '1px solid #262f42' }}>
          <Stack gap="sm">
            <Text fw={700} size="sm">
              Puzzle Filters
            </Text>
            <Select
              label="Difficulty"
              size="xs"
              value={ratingPreset}
              onChange={(v) => v && setRatingPreset(v)}
              data={RATING_PRESETS.map((r) => ({ value: r.value, label: r.label }))}
            />
            <TextInput
              label="Include themes (optional)"
              size="xs"
              placeholder="e.g. fork, pin, mateIn2, endgame"
              value={themeFilter}
              onChange={(e) => setThemeFilter(e.currentTarget.value)}
            />
            <TextInput
              label="Exclude themes (optional)"
              size="xs"
              placeholder="e.g. mateIn1, endgame"
              value={excludeThemeFilter}
              onChange={(e) => setExcludeThemeFilter(e.currentTarget.value)}
            />
            <Button size="xs" variant="light" onClick={() => loadNextPuzzle(session?.puzzle_db_id ?? null)}>
              Apply & Load Puzzle
            </Button>
          </Stack>
        </Paper>

        {/* PuzzleDatabase/ Compressed Importer */}
        <Paper p="md" radius="md" bg="#181d28" style={{ border: '1px solid #262f42' }}>
          <Stack gap="xs">
            <Group justify="space-between">
              <Text fw={700} size="sm">
                Puzzle Database
              </Text>
              {stats && (
                <Badge size="sm" variant="light">
                  {stats.total_puzzles.toLocaleString()} puzzles · {stats.solved_puzzles} solved
                </Badge>
              )}
            </Group>

            <Text size="xs" c="dimmed">
              Folder watched: <code>{paths.workspace_puzzle_dir}</code> (or{' '}
              <code>{paths.data_puzzle_dir}</code>)
            </Text>
            <Text size="xs" c="dimmed">
              Automatically uncompresses <code>.zip</code>, <code>.tar</code>,{' '}
              <code>.tar.gz</code>, <code>.tar.zst</code>, <code>.tar.bz2</code>,{' '}
              <code>.tar.xz</code>, <code>.csv.zst</code>, <code>.gz</code>, and <code>.pgn</code>.
            </Text>
            <Text size="xs" c="dimmed">
              PGN puzzle collections must contain a <code>[FEN "..."]</code> tag per game;
              standard game archives are not puzzles.
            </Text>

            {importNote && (
              <Alert color="teal" variant="light" py={6}>
                <Text size="xs">{importNote}</Text>
              </Alert>
            )}
            {error && (
              <Alert color="red" variant="light" py={6}>
                <Text size="xs">{error}</Text>
              </Alert>
            )}

            <Group grow gap="xs">
              <Button
                size="xs"
                variant="light"
                leftSection={<IconRefresh size={14} />}
                loading={importing}
                onClick={() => scanAndRefresh(false)}
              >
                Scan Folder
              </Button>
              <Button
                size="xs"
                variant="default"
                leftSection={<IconFolderOpen size={14} />}
                loading={importing}
                onClick={handleBrowseArchive}
              >
                Import Archive
              </Button>
            </Group>
          </Stack>
        </Paper>
      </Stack>
    </Box>
  );
}
