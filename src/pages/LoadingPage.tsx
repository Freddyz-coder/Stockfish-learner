import { useEffect, useRef, useState } from 'react';
import { Alert, Box, Button, Group, Paper, Stack, Text, Title } from '@mantine/core';
import {
  IconChartBar,
  IconCheck,
  IconCrown,
  IconStar,
  IconTrophy,
} from '@tabler/icons-react';
import { api } from '../api';
import type {
  AccountCheckResult,
  DownloadProgressEvent,
  ReliabilityTier,
  SyncTrainResponse,
} from '../types';

interface LoadingPageProps {
  account: AccountCheckResult;
  onFinished: (response: SyncTrainResponse) => void;
  onCancelBack: () => void;
}

const TIERS: {
  key: ReliabilityTier;
  label: string;
  range: string;
  color: string;
  icon: typeof IconChartBar;
}[] = [
  { key: 'scarce', label: 'Scarce', range: '(0 – 100)', color: '#3b82f6', icon: IconChartBar },
  { key: 'limited', label: 'Limited', range: '(101 – 500)', color: '#22c55e', icon: IconStar },
  { key: 'good', label: 'Good', range: '(501 – 1499)', color: '#10b981', icon: IconTrophy },
  { key: 'great', label: 'Great', range: '(1500+)', color: '#eab308', icon: IconCrown },
];

function tierIndex(count: number): number {
  if (count <= 100) return 0;
  if (count <= 500) return 1;
  if (count <= 1499) return 2;
  return 3;
}

export function LoadingPage({ account, onFinished, onCancelBack }: LoadingPageProps) {
  const [progress, setProgress] = useState<DownloadProgressEvent>({
    platform: account.platform,
    username: account.username,
    stage: 'downloading',
    downloaded_games: 0,
    target_games: Math.max(1, Math.min(3000, account.official_game_count)),
    official_game_count: account.official_game_count,
    tier: 'scarce',
    message: `Connecting to ${account.platform === 'lichess' ? 'Lichess' : 'Chess.com'}...`,
  });
  const [doneResult, setDoneResult] = useState<SyncTrainResponse | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const startedRef = useRef(false);

  useEffect(() => {
    let unlisten: (() => void) | null = null;
    let active = true;

    (async () => {
      unlisten = await api.onSyncProgress((ev) => {
        if (active) setProgress(ev);
      });

      if (startedRef.current) return;
      startedRef.current = true;

      try {
        const res = await api.startSyncAndTrain(
          account.platform,
          account.username,
          true
        );
        if (active) {
          setDoneResult(res);
        }
      } catch (err) {
        if (active) {
          setErrorMsg(String(err));
        }
      }
    })();

    return () => {
      active = false;
      if (unlisten) unlisten();
    };
  }, [account.platform, account.username]);

  const reachedTierIdx = tierIndex(account.official_game_count);
  const pct =
    doneResult !== null
      ? 100
      : progress.stage === 'training'
        ? 88
        : Math.min(
            82,
            Math.max(
              8,
              Math.round(
                (progress.downloaded_games / Math.max(1, progress.target_games)) * 82
              )
            )
          );

  return (
    <Box className="welcome-bg">
      <Paper
        radius="lg"
        p={36}
        style={{
          width: '100%',
          maxWidth: 640,
          backgroundColor: 'rgba(22, 27, 38, 0.94)',
          border: '1px solid #262f42',
          boxShadow: '0 24px 60px rgba(0, 0, 0, 0.45)',
        }}
      >
        <Stack gap="xl" align="center">
          <Stack gap={4} align="center">
            <Title order={2} fz={26} fw={800} c="#f1f5f9">
              {doneResult ? 'Profile Ready' : 'Analyzing your games...'}
            </Title>
            <Text size="sm" c="dimmed">
              Building your player profile for <strong>{account.username}</strong> (
              {account.official_game_count.toLocaleString()} official human games)
            </Text>
          </Stack>

          {/* 4 Tier Circles matching ExpectedOutputMockUp.png */}
          <Group justify="space-between" style={{ width: '100%', maxWidth: 520 }} wrap="nowrap">
            {TIERS.map((tier, idx) => {
              const isPassed = idx < reachedTierIdx;
              const isReached = idx === reachedTierIdx;
              const isHighlighted = isPassed || isReached;
              const Icon = tier.icon;
              const circleBg = isPassed
                ? '#22c55e'
                : isReached
                  ? tier.color
                  : '#343c4e';
              const badgeAboveBg = isHighlighted ? '#22c55e' : '#3a4254';

              return (
                <Stack key={tier.key} gap={6} align="center" style={{ flex: 1 }}>
                  <Box
                    style={{
                      width: 22,
                      height: 22,
                      borderRadius: '50%',
                      backgroundColor: badgeAboveBg,
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'center',
                    }}
                  >
                    {isHighlighted && <IconCheck size={14} color="#061209" stroke={3} />}
                  </Box>

                  <Box
                    style={{
                      width: 58,
                      height: 58,
                      borderRadius: '50%',
                      backgroundColor: circleBg,
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'center',
                      boxShadow: isReached
                        ? `0 0 0 3px rgba(255,255,255,0.18), 0 8px 20px ${tier.color}44`
                        : undefined,
                    }}
                  >
                    <Icon size={28} color={isHighlighted ? '#ffffff' : '#94a3b8'} />
                  </Box>

                  <Text
                    size="sm"
                    fw={isReached ? 800 : isPassed ? 700 : 500}
                    c={isHighlighted ? '#f1f5f9' : '#7c8599'}
                  >
                    {tier.label}
                  </Text>
                  <Text size="xs" c={isHighlighted ? '#9fb0c8' : '#646d80'}>
                    {tier.range}
                  </Text>
                </Stack>
              );
            })}
          </Group>

          <Stack gap={8} style={{ width: '100%' }}>
            <div className="pill-progress-outer">
              <div className="pill-progress-inner" style={{ width: `${pct}%` }} />
            </div>
            <Group justify="space-between">
              <Text size="xs" c="dimmed">
                {doneResult ? 'Completed' : progress.message}
              </Text>
              <Text size="xs" c="dimmed">
                {progress.downloaded_games.toLocaleString()} games ingested
              </Text>
            </Group>
          </Stack>

          <Text size="xs" c="dimmed" ta="center">
            All learning metrics and behavioral cloning are enabled at every tier; tiers indicate statistical confidence.
          </Text>

          {errorMsg && (
            <Alert color="red" variant="light" style={{ width: '100%' }}>
              <Stack gap="xs">
                <Text size="sm">{errorMsg}</Text>
                <Button variant="subtle" color="gray" size="xs" onClick={onCancelBack}>
                  Back to Setup
                </Button>
              </Stack>
            </Alert>
          )}

          {doneResult && (
            <Stack gap="sm" align="center" style={{ width: '100%' }}>
              <Alert color="teal" variant="light" style={{ width: '100%' }}>
                <Text size="xs">
                  Stored {doneResult.game_counts.total_stored.toLocaleString()} unique games (
                  {doneResult.ingested_new} new, {doneResult.duplicates_skipped} duplicates skipped).
                  {doneResult.validation_report
                    ? ` Held-out test accuracy: ${(doneResult.validation_report.top1_accuracy * 100).toFixed(1)}% Top-1 / ${(doneResult.validation_report.top3_accuracy * 100).toFixed(1)}% Top-3.`
                    : doneResult.training_error
                      ? ` Note: ${doneResult.training_error}`
                      : ''}
                </Text>
              </Alert>

              <Button
                fullWidth
                size="md"
                color="green"
                onClick={() => onFinished(doneResult)}
              >
                Continue
              </Button>
            </Stack>
          )}
        </Stack>
      </Paper>
    </Box>
  );
}
