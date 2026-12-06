import { useEffect, useState } from 'react';
import {
  Badge,
  Button,
  Group,
  Paper,
  SimpleGrid,
  Stack,
  Text,
  Tooltip,
} from '@mantine/core';
import {
  IconAnalyze,
  IconBook,
  IconChartBar,
  IconChess,
  IconPuzzle,
  IconSettings,
} from '@tabler/icons-react';
import { api } from '../api';
import type {
  AppRoute,
  EngineStatus,
  LocalGameRecord,
  ProfileRecord,
  PuzzleDatabaseStats,
} from '../types';

interface HomePageProps {
  activeProfile: ProfileRecord | null;
  engineStatus: EngineStatus | null;
  onNavigate: (route: AppRoute) => void;
}

export function HomePage({
  activeProfile,
  engineStatus,
  onNavigate,
}: HomePageProps) {
  const [recentGames, setRecentGames] = useState<LocalGameRecord[]>([]);
  const [puzzleStats, setPuzzleStats] = useState<PuzzleDatabaseStats | null>(null);

  useEffect(() => {
    api.listLocalGames().then(setRecentGames).catch(() => {});
    api.getPuzzleStats().then(setPuzzleStats).catch(() => {});
  }, []);

  return (
    <Stack gap="xl" style={{ maxWidth: 1180, margin: '0 auto' }}>
      {/* Top header status strip */}
      <Group justify="space-between" align="center">
        <Group gap="sm">
          <Badge color="blue" variant="light" size="md">
            {activeProfile
              ? `${activeProfile.username} (${activeProfile.platform}) · ${activeProfile.tier.toUpperCase()}`
              : 'No profile synced'}
          </Badge>
          <Badge color={engineStatus?.found ? 'green' : 'yellow'} variant="light" size="md">
            {engineStatus?.found
              ? engineStatus.engine_name || 'Engine Ready'
              : 'Stockfish not found in stockfish/'}
          </Badge>
          {puzzleStats && (
            <Badge color="violet" variant="light" size="md">
              {puzzleStats.total_puzzles.toLocaleString()} puzzles loaded
            </Badge>
          )}
        </Group>

        <Button
          size="xs"
          variant="default"
          leftSection={<IconSettings size={14} />}
          onClick={() => onNavigate('settings')}
        >
          Settings
        </Button>
      </Group>

      {/* Square Card Selection Row matching En Croissant layout */}
      <SimpleGrid cols={{ base: 1, sm: 2, md: 4 }} spacing="md">
        <div className="home-card">
          <Stack align="center" gap={6} ta="center">
            <IconChess size={38} stroke={1.6} color="#e2e8f0" />
            <Text fw={700} size="md" c="#f8fafc" mt={4}>
              Play Chess
            </Text>
            <Text size="xs" c="dimmed">
              Play against Stockfish, your learned style, or a friend
            </Text>
          </Stack>
          <Button
            fullWidth
            color="blue"
            variant="light"
            mt="md"
            onClick={() => onNavigate('play')}
          >
            Play
          </Button>
        </div>

        <Tooltip label="Visual placeholder only (disabled in this version)" withArrow>
          <div className="home-card disabled">
            <Stack align="center" gap={6} ta="center">
              <IconAnalyze size={38} stroke={1.6} color="#94a3b8" />
              <Text fw={700} size="md" c="#cbd5e1" mt={4}>
                Analysis Board
              </Text>
              <Text size="xs" c="dimmed">
                Analyze a game or position
              </Text>
            </Stack>
            <Button fullWidth variant="default" disabled mt="md">
              Open
            </Button>
          </div>
        </Tooltip>

        <div className="home-card">
          <Stack align="center" gap={6} ta="center">
            <IconPuzzle size={38} stroke={1.6} color="#e2e8f0" />
            <Text fw={700} size="md" c="#f8fafc" mt={4}>
              Puzzles
            </Text>
            <Text size="xs" c="dimmed">
              Train tactics from compressed archives in PuzzleDatabase/
            </Text>
          </Stack>
          <Button
            fullWidth
            color="blue"
            variant="light"
            mt="md"
            onClick={() => onNavigate('puzzles')}
          >
            Train
          </Button>
        </div>

        <div className="home-card">
          <Stack align="center" gap={6} ta="center">
            <IconChartBar size={38} stroke={1.6} color="#e2e8f0" />
            <Text fw={700} size="md" c="#f8fafc" mt={4}>
              Player Profile
            </Text>
            <Text size="xs" c="dimmed">
              Inspect your learned style traits & model accuracy
            </Text>
          </Stack>
          <Button
            fullWidth
            color="blue"
            variant="light"
            mt="md"
            disabled={!activeProfile}
            onClick={() => onNavigate('profile')}
          >
            View
          </Button>
        </div>
      </SimpleGrid>

      {/* Recent Games section matching En Croissant bottom panel */}
      <Paper p="lg" radius="md" bg="#181d28" style={{ border: '1px solid #262f42' }}>
        <Stack gap="sm">
          <Text fw={700} size="md" c="#f1f5f9">
            Recent Games
          </Text>
          {recentGames.length === 0 ? (
            <Text size="sm" c="dimmed">
              No local games played yet. Click Play on Play Chess to start a full-scale match.
            </Text>
          ) : (
            <Stack gap="xs">
              {recentGames.slice(0, 8).map((g) => (
                <Group
                  key={g.id}
                  justify="space-between"
                  p="xs"
                  style={{
                    borderRadius: 8,
                    backgroundColor: '#131722',
                    border: '1px solid #22293a',
                  }}
                >
                  <Group gap="sm">
                    <IconBook size={16} color="#94a3b8" />
                    <Text size="sm" fw={600} c="#e2e8f0">
                      {g.opening_name || 'Local Match'}
                    </Text>
                    {g.eco_code && (
                      <Badge size="xs" variant="light">
                        {g.eco_code}
                      </Badge>
                    )}
                    <Badge size="xs" variant="outline" color="gray">
                      {g.mode}
                    </Badge>
                  </Group>
                  <Group gap="sm">
                    <Badge size="sm" color="blue" variant="light">
                      {g.result}
                    </Badge>
                    <Text size="xs" c="dimmed">
                      {new Date(g.created_at).toLocaleDateString()}
                    </Text>
                  </Group>
                </Group>
              ))}
            </Stack>
          )}
        </Stack>
      </Paper>
    </Stack>
  );
}
