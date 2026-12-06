import { useEffect, useState } from 'react';
import {
  Alert,
  Badge,
  Button,
  Grid,
  Group,
  Paper,
  Progress,
  ScrollArea,
  Select,
  Stack,
  Switch,
  Table,
  Text,
  Title,
} from '@mantine/core';
import {
  IconAlertCircle,
  IconCpu,
  IconRefresh,
} from '@tabler/icons-react';
import { api } from '../api';
import type {
  CalibrationResponse,
  DetailedProfileMetric,
  ProfileDashboardPayload,
  ProfileRecord,
} from '../types';

interface ProfilePageProps {
  activeProfile: ProfileRecord | null;
}

function findMetric(metrics: DetailedProfileMetric[], key: string): DetailedProfileMetric | undefined {
  return metrics.find((m) => m.metric_key === key);
}

function formatPct(val: number | null | undefined): string {
  if (val === null || val === undefined) return 'Not enough data';
  return `${Math.round(val * 100)}%`;
}

export function ProfilePage({ activeProfile }: ProfilePageProps) {
  const [viewMode, setViewMode] = useState<'simple' | 'advanced'>('simple');
  const [profiles, setProfiles] = useState<ProfileRecord[]>([]);
  const [selectedId, setSelectedId] = useState<number | null>(activeProfile?.id ?? null);
  const [dashboard, setDashboard] = useState<ProfileDashboardPayload | null>(null);
  const [loading, setLoading] = useState(false);
  const [retraining, setRetraining] = useState(false);
  const [calibrating, setCalibrating] = useState(false);
  const [calibration, setCalibration] = useState<CalibrationResponse | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api.listProfiles().then((list) => {
      setProfiles(list);
      if (!selectedId && list.length > 0) {
        setSelectedId(activeProfile?.id ?? list[0].id);
      }
    });
  }, [activeProfile]);

  const loadDashboard = async (pid: number) => {
    setLoading(true);
    setError(null);
    try {
      const data = await api.getProfileDashboard(pid);
      setDashboard(data);
    } catch (err) {
      setError(String(err));
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    if (selectedId) {
      void loadDashboard(selectedId);
    }
  }, [selectedId]);

  const handleRetrain = async () => {
    if (!selectedId) return;
    setRetraining(true);
    setError(null);
    try {
      const updated = await api.retrainProfileModel(selectedId);
      setDashboard(updated);
    } catch (err) {
      setError(String(err));
    } finally {
      setRetraining(false);
    }
  };

  const handleCalibrate = async () => {
    if (!selectedId) return;
    setCalibrating(true);
    setError(null);
    try {
      const res = await api.runEngineCalibration(selectedId, 100);
      setCalibration(res);
    } catch (err) {
      setError(String(err));
    } finally {
      setCalibrating(false);
    }
  };

  const val = dashboard?.validation_report ?? null;
  const metrics = dashboard?.profile_summary.metrics ?? [];

  const mCastle = findMetric(metrics, 'castling_any_rate');
  const mCastleK = findMetric(metrics, 'castling_kingside_rate');
  const mQueenTrade = findMetric(metrics, 'exchange_queen_rate');
  const mBnTrade = findMetric(metrics, 'exchange_bn_rate');
  const mKingAtk = findMetric(metrics, 'style_king_zone_attack');
  const mWinCap = findMetric(metrics, 'tactical_win_cap_conv');
  const mQuiet = findMetric(metrics, 'style_quiet_maneuver');

  return (
    <Stack gap="lg">
      <Group justify="space-between" align="center" wrap="nowrap" gap="md">
        <div>
          <Title order={2} fw={800}>
            Player Profile
          </Title>
          <Text size="sm" c="dimmed">
            Your playing style summary and model diagnostics
          </Text>
        </div>

        <Group gap="md" wrap="nowrap">
          <Group
            gap={8}
            wrap="nowrap"
            px={10}
            py={5}
            style={{
              borderRadius: 8,
              backgroundColor: '#181d28',
              border: '1px solid #262f42',
            }}
          >
            <Text size="xs" fw={viewMode === 'simple' ? 700 : 400} c={viewMode === 'simple' ? '#f8fafc' : 'dimmed'}>
              Simple
            </Text>
            <Switch
              size="sm"
              checked={viewMode === 'advanced'}
              onChange={(e) => setViewMode(e.currentTarget.checked ? 'advanced' : 'simple')}
              aria-label="Toggle Simple or Advanced profile view"
            />
            <Text size="xs" fw={viewMode === 'advanced' ? 700 : 400} c={viewMode === 'advanced' ? '#f8fafc' : 'dimmed'}>
              Advanced
            </Text>
          </Group>

          {profiles.length > 0 && (
            <Select
              size="sm"
              w={220}
              value={selectedId ? String(selectedId) : null}
              onChange={(v) => v && setSelectedId(Number(v))}
              data={profiles.map((p) => ({
                value: String(p.id),
                label: `${p.username} (${p.platform})`,
              }))}
            />
          )}
          <Button
            size="sm"
            variant="light"
            leftSection={<IconRefresh size={15} />}
            loading={retraining}
            disabled={!selectedId}
            onClick={handleRetrain}
          >
            Retrain
          </Button>
        </Group>
      </Group>

      {error && (
        <Alert color="red" variant="light" icon={<IconAlertCircle size={16} />}>
          <Text size="xs">{error}</Text>
        </Alert>
      )}

      {calibration && (
        <Alert color="blue" variant="light">
          <Text size="xs">
            Selective Stockfish Calibration ({calibration.positions_evaluated} sampled positions at
            depth 10): Mean ACPL = <strong>{calibration.mean_acpl.toFixed(1)} cp</strong> ·
            Blunders (&ge;200 cp) = <strong>{calibration.blunders}</strong>
          </Text>
        </Alert>
      )}

      {loading && !dashboard && (
        <Text size="sm" c="dimmed">
          Loading player profile...
        </Text>
      )}

      {dashboard && viewMode === 'simple' && (
        <Stack gap="lg">
          {/* Simple Overview Banner */}
          <Paper p="lg" radius="md" bg="#181d28" style={{ border: '1px solid #262f42' }}>
            <Group justify="space-between" wrap="wrap">
              <Stack gap={4}>
                <Group gap="sm">
                  <Title order={4}>{dashboard.profile.username}</Title>
                  <Badge color="blue" variant="filled">
                    {dashboard.profile.tier.toUpperCase()} DATA
                  </Badge>
                </Group>
                <Text size="sm" c="dimmed">
                  Learned from <strong>{dashboard.game_counts.total_stored.toLocaleString()}</strong>{' '}
                  games ({dashboard.profile.official_game_count.toLocaleString()} official human games).
                </Text>
              </Stack>
              {dashboard.profile.official_game_count < 101 && (
                <Badge color="yellow" variant="light">
                  Early estimate — more games improve accuracy
                </Badge>
              )}
            </Group>
          </Paper>

          {/* Simple AI Match Score */}
          {val && (
            <Grid>
              <Grid.Col span={{ base: 12, md: 4 }}>
                <Paper p="md" radius="md" bg="#181d28" style={{ border: '1px solid #262f42' }}>
                  <Text size="xs" c="dimmed">
                    Exact Move Match
                  </Text>
                  <Text fz={28} fw={800} c="#4ade80">
                    {Math.round(val.top1_accuracy * 100)}%
                  </Text>
                  <Progress value={val.top1_accuracy * 100} color="green" size="sm" my="xs" />
                  <Text size="xs" c="dimmed">
                    The AI picks your exact move {Math.round(val.top1_accuracy * 100)}% of the time
                    (vs {Math.round(val.random_baseline_top1 * 100)}% random guessing).
                  </Text>
                </Paper>
              </Grid.Col>

              <Grid.Col span={{ base: 12, md: 4 }}>
                <Paper p="md" radius="md" bg="#181d28" style={{ border: '1px solid #262f42' }}>
                  <Text size="xs" c="dimmed">
                    Top-3 Move Match
                  </Text>
                  <Text fz={28} fw={800} c="#60a5fa">
                    {Math.round(val.top3_accuracy * 100)}%
                  </Text>
                  <Progress value={val.top3_accuracy * 100} color="blue" size="sm" my="xs" />
                  <Text size="xs" c="dimmed">
                    Your chosen move is among the AI&apos;s top 3 picks{' '}
                    {Math.round(val.top3_accuracy * 100)}% of the time.
                  </Text>
                </Paper>
              </Grid.Col>

              <Grid.Col span={{ base: 12, md: 4 }}>
                <Paper p="md" radius="md" bg="#181d28" style={{ border: '1px solid #262f42' }}>
                  <Text size="xs" c="dimmed">
                    Opening Repertoire Match
                  </Text>
                  <Text fz={28} fw={800} c="#c084fc">
                    {val.opening_cosine_similarity !== null
                      ? `${Math.round(val.opening_cosine_similarity * 100)}%`
                      : 'N/A'}
                  </Text>
                  <Progress
                    value={(val.opening_cosine_similarity ?? 0) * 100}
                    color="violet"
                    size="sm"
                    my="xs"
                  />
                  <Text size="xs" c="dimmed">
                    How closely Custom Stockfish follows your real opening choices.
                  </Text>
                </Paper>
              </Grid.Col>
            </Grid>
          )}

          {/* Simple Style Personality Cards */}
          <Paper p="lg" radius="md" bg="#181d28" style={{ border: '1px solid #262f42' }}>
            <Title order={4} mb="md">
              Your Playing Style in Plain Words
            </Title>
            <Grid>
              <Grid.Col span={{ base: 12, md: 6 }}>
                <Stack gap="sm">
                  <Paper p="sm" radius="md" bg="#131822">
                    <Group justify="space-between" mb={4}>
                      <Text size="sm" fw={700}>
                        Castling Safety
                      </Text>
                      <Text size="sm" fw={700} c="#60a5fa">
                        {formatPct(mCastle?.value)}
                      </Text>
                    </Group>
                    <Progress value={(mCastle?.value ?? 0) * 100} color="blue" size="xs" mb={6} />
                    <Text size="xs" c="dimmed">
                      You castle in {formatPct(mCastle?.value)} of games (Kingside:{' '}
                      {formatPct(mCastleK?.value)}).
                    </Text>
                  </Paper>

                  <Paper p="sm" radius="md" bg="#131822">
                    <Group justify="space-between" mb={4}>
                      <Text size="sm" fw={700}>
                        Queen & Piece Trading
                      </Text>
                      <Text size="sm" fw={700} c="#4ade80">
                        {formatPct(mQueenTrade?.value)}
                      </Text>
                    </Group>
                    <Progress
                      value={(mQueenTrade?.value ?? 0) * 100}
                      color="green"
                      size="xs"
                      mb={6}
                    />
                    <Text size="xs" c="dimmed">
                      When offered a queen trade, you accept {formatPct(mQueenTrade?.value)} of the
                      time. You trade bishop for knight {formatPct(mBnTrade?.value)} of the time.
                    </Text>
                  </Paper>

                  <Paper p="sm" radius="md" bg="#131822">
                    <Group justify="space-between" mb={4}>
                      <Text size="sm" fw={700}>
                        King-Side Aggression
                      </Text>
                      <Text size="sm" fw={700} c="#f97316">
                        {formatPct(mKingAtk?.value)}
                      </Text>
                    </Group>
                    <Progress
                      value={(mKingAtk?.value ?? 0) * 100}
                      color="orange"
                      size="xs"
                      mb={6}
                    />
                    <Text size="xs" c="dimmed">
                      {formatPct(mKingAtk?.value)} of your moves put pressure near the opponent&apos;s
                      king.
                    </Text>
                  </Paper>
                </Stack>
              </Grid.Col>

              <Grid.Col span={{ base: 12, md: 6 }}>
                <Stack gap="sm">
                  <Paper p="sm" radius="md" bg="#131822">
                    <Group justify="space-between" mb={4}>
                      <Text size="sm" fw={700}>
                        Spotting Free Captures
                      </Text>
                      <Text size="sm" fw={700} c="#22c55e">
                        {formatPct(mWinCap?.value)}
                      </Text>
                    </Group>
                    <Progress value={(mWinCap?.value ?? 0) * 100} color="teal" size="xs" mb={6} />
                    <Text size="xs" c="dimmed">
                      When a winning capture is available on the board, you spot and play it{' '}
                      {formatPct(mWinCap?.value)} of the time.
                    </Text>
                  </Paper>

                  <Paper p="sm" radius="md" bg="#131822">
                    <Group justify="space-between" mb={4}>
                      <Text size="sm" fw={700}>
                        Quiet Maneuvering vs Action
                      </Text>
                      <Text size="sm" fw={700} c="#94a3b8">
                        {formatPct(mQuiet?.value)}
                      </Text>
                    </Group>
                    <Progress value={(mQuiet?.value ?? 0) * 100} color="gray" size="xs" mb={6} />
                    <Text size="xs" c="dimmed">
                      About {formatPct(mQuiet?.value)} of your moves are calm positional setups rather
                      than immediate captures or checks.
                    </Text>
                  </Paper>

                  <Paper p="sm" radius="md" bg="#131822">
                    <Text size="sm" fw={700} mb={6}>
                      Most Played Openings
                    </Text>
                    <ScrollArea h={135}>
                      <Table fz="xs" striped>
                        <Table.Tbody>
                          {dashboard.profile_summary.top_openings.slice(0, 6).map((op, i) => (
                            <Table.Tr key={`${op.eco}-${op.color}-${i}`}>
                              <Table.Td w={64} style={{ whiteSpace: 'nowrap' }}>
                                <Badge size="xs" w="auto" style={{ flexShrink: 0 }}>
                                  {op.eco}
                                </Badge>
                              </Table.Td>
                              <Table.Td>{op.name}</Table.Td>
                              <Table.Td w={56}>{op.color}</Table.Td>
                              <Table.Td w={92} style={{ whiteSpace: 'nowrap' }}>
                                {op.wins}W-{op.draws}D-{op.losses}L
                              </Table.Td>
                            </Table.Tr>
                          ))}
                        </Table.Tbody>
                      </Table>
                    </ScrollArea>
                  </Paper>
                </Stack>
              </Grid.Col>
            </Grid>
          </Paper>
        </Stack>
      )}

      {dashboard && viewMode === 'advanced' && (
        <>
          {/* Dataset & Tier Reliability Summary */}
          <Paper p="md" radius="md" bg="#181d28" style={{ border: '1px solid #262f42' }}>
            <Group justify="space-between" wrap="wrap" gap="md">
              <Group gap="md">
                <Badge size="lg" color="blue" variant="filled">
                  Tier: {dashboard.profile.tier.toUpperCase()}
                </Badge>
                <Text size="sm">
                  Official human games:{' '}
                  <strong>{dashboard.profile.official_game_count.toLocaleString()}</strong>
                </Text>
                <Text size="xs" c="dimmed">
                  Stored: {dashboard.game_counts.platform_human} human ·{' '}
                  {dashboard.game_counts.vs_computer} vs-computer ·{' '}
                  {dashboard.game_counts.imported} imported
                </Text>
              </Group>

              <Group gap="xs">
                <Badge variant="outline" color="gray">
                  Train: {dashboard.game_counts.train_count}
                </Badge>
                <Badge variant="outline" color="gray">
                  Val: {dashboard.game_counts.val_count}
                </Badge>
                <Badge variant="outline" color="gray">
                  Test: {dashboard.game_counts.test_count}
                </Badge>
                <Button
                  size="xs"
                  variant="default"
                  leftSection={<IconCpu size={14} />}
                  loading={calibrating}
                  disabled={!selectedId}
                  onClick={handleCalibrate}
                >
                  Selective Stockfish Calibration
                </Button>
              </Group>
            </Group>
          </Paper>

          {/* Held-Out Behavioral Model Validation */}
          {val && (
            <Paper p="md" radius="md" bg="#181d28" style={{ border: '1px solid #262f42' }}>
              <Stack gap="md">
                <Group justify="space-between">
                  <div>
                    <Title order={4}>Behavioral Cloning Validation (Held-Out Test Games)</Title>
                    <Text size="xs" c="dimmed">
                      Pure-Rust Listwise Softmax GBDT ({val.trees_trained} trees · temp{' '}
                      {val.calibrated_temperature.toFixed(2)} · trained in{' '}
                      {val.training_duration_ms} ms ·{' '}
                      {(val.model_size_bytes / 1024).toFixed(1)} KB)
                    </Text>
                  </div>
                  <Badge color="teal" variant="light">
                    Inference p50: {val.inference_p50_ms.toFixed(2)} ms · p95:{' '}
                    {val.inference_p95_ms.toFixed(2)} ms
                  </Badge>
                </Group>

                {val.warning && (
                  <Alert color="yellow" variant="light" py={6}>
                    <Text size="xs">{val.warning}</Text>
                  </Alert>
                )}

                <Grid>
                  <Grid.Col span={{ base: 12, md: 3 }}>
                    <Paper p="sm" radius="md" bg="#131822">
                      <Text size="xs" c="dimmed">
                        Top-1 Move Accuracy
                      </Text>
                      <Text fz={24} fw={800} c="#4ade80">
                        {(val.top1_accuracy * 100).toFixed(1)}%
                      </Text>
                      <Text size="xs" c="dimmed">
                        Random: {(val.random_baseline_top1 * 100).toFixed(1)}% · SEE Heuristic:{' '}
                        {(val.heuristic_baseline_top1 * 100).toFixed(1)}%
                      </Text>
                    </Paper>
                  </Grid.Col>

                  <Grid.Col span={{ base: 12, md: 3 }}>
                    <Paper p="sm" radius="md" bg="#131822">
                      <Text size="xs" c="dimmed">
                        Top-3 Move Accuracy
                      </Text>
                      <Text fz={24} fw={800} c="#60a5fa">
                        {(val.top3_accuracy * 100).toFixed(1)}%
                      </Text>
                      <Text size="xs" c="dimmed">
                        Random: {(val.random_baseline_top3 * 100).toFixed(1)}% · SEE Heuristic:{' '}
                        {(val.heuristic_baseline_top3 * 100).toFixed(1)}%
                      </Text>
                    </Paper>
                  </Grid.Col>

                  <Grid.Col span={{ base: 12, md: 3 }}>
                    <Paper p="sm" radius="md" bg="#131822">
                      <Text size="xs" c="dimmed">
                        Mean Reciprocal Rank (MRR)
                      </Text>
                      <Text fz={24} fw={800}>
                        {val.mrr.toFixed(3)}
                      </Text>
                      <Text size="xs" c="dimmed">
                        Test NLL: {val.test_nll.toFixed(3)} (Val: {val.val_nll.toFixed(3)})
                      </Text>
                    </Paper>
                  </Grid.Col>

                  <Grid.Col span={{ base: 12, md: 3 }}>
                    <Paper p="sm" radius="md" bg="#131822">
                      <Text size="xs" c="dimmed">
                        Opening Similarity (Cosine)
                      </Text>
                      <Text fz={24} fw={800}>
                        {val.opening_cosine_similarity !== null
                          ? `${(val.opening_cosine_similarity * 100).toFixed(1)}%`
                          : 'N/A'}
                      </Text>
                      <Text size="xs" c="dimmed">
                        {val.test_positions.toLocaleString()} held-out positions
                      </Text>
                    </Paper>
                  </Grid.Col>
                </Grid>

                <Grid>
                  <Grid.Col span={{ base: 12, md: 6 }}>
                    <Text size="xs" fw={700} c="dimmed" mb={6}>
                      TACTICAL & POSITIONAL TENDENCY SIMILARITY (ACTUAL vs TOP-1 MODEL)
                    </Text>
                    <Table fz="xs" striped>
                      <Table.Thead>
                        <Table.Tr>
                          <Table.Th>Behavior</Table.Th>
                          <Table.Th>Your Actual</Table.Th>
                          <Table.Th>Model Top-1</Table.Th>
                          <Table.Th>Delta</Table.Th>
                        </Table.Tr>
                      </Table.Thead>
                      <Table.Tbody>
                        {val.tactical_comparisons.map((row) => (
                          <Table.Tr key={row.label}>
                            <Table.Td>{row.label}</Table.Td>
                            <Table.Td>{(row.actual_rate * 100).toFixed(1)}%</Table.Td>
                            <Table.Td>{(row.predicted_rate * 100).toFixed(1)}%</Table.Td>
                            <Table.Td>{(row.abs_diff * 100).toFixed(1)} pp</Table.Td>
                          </Table.Tr>
                        ))}
                      </Table.Tbody>
                    </Table>
                  </Grid.Col>

                  <Grid.Col span={{ base: 12, md: 6 }}>
                    <Text size="xs" fw={700} c="dimmed" mb={6}>
                      EXCHANGE TENDENCY SIMILARITY & TOP FEATURE IMPORTANCES
                    </Text>
                    <Table fz="xs" striped mb="sm">
                      <Table.Thead>
                        <Table.Tr>
                          <Table.Th>Legal Trade Context</Table.Th>
                          <Table.Th>Your Rate</Table.Th>
                          <Table.Th>Model Rate</Table.Th>
                          <Table.Th>n</Table.Th>
                        </Table.Tr>
                      </Table.Thead>
                      <Table.Tbody>
                        {val.exchange_comparisons.map((row) => (
                          <Table.Tr key={row.label}>
                            <Table.Td>{row.label}</Table.Td>
                            <Table.Td>{(row.actual_rate * 100).toFixed(1)}%</Table.Td>
                            <Table.Td>{(row.predicted_rate * 100).toFixed(1)}%</Table.Td>
                            <Table.Td>{row.sample_count}</Table.Td>
                          </Table.Tr>
                        ))}
                      </Table.Tbody>
                    </Table>

                    <Stack gap={4}>
                      {val.top_feature_importances.slice(0, 6).map(([name, imp]) => (
                        <Group key={name} justify="space-between" gap="xs">
                          <Text size="xs" w={180} truncate>
                            <code>{name}</code>
                          </Text>
                          <Progress value={Math.min(100, imp * 350)} size="xs" style={{ flex: 1 }} />
                          <Text size="xs" c="dimmed" w={44} ta="right">
                            {(imp * 100).toFixed(1)}%
                          </Text>
                        </Group>
                      ))}
                    </Stack>
                  </Grid.Col>
                </Grid>
              </Stack>
            </Paper>
          )}

          {/* Directly Measured vs Heuristic Metrics with Wilson CIs */}
          <Grid>
            <Grid.Col span={{ base: 12, md: 7 }}>
              <Paper p="md" radius="md" bg="#181d28" style={{ border: '1px solid #262f42' }}>
                <Title order={4} mb="sm">
                  Profile Statistics & Confidence Intervals
                </Title>
                <ScrollArea h={340}>
                  <Table fz="xs" striped>
                    <Table.Thead>
                      <Table.Tr>
                        <Table.Th>Metric</Table.Th>
                        <Table.Th>Type</Table.Th>
                        <Table.Th>Rate (95% CI)</Table.Th>
                        <Table.Th>Sample</Table.Th>
                      </Table.Tr>
                    </Table.Thead>
                    <Table.Tbody>
                      {dashboard.profile_summary.metrics.map((m) => (
                        <Table.Tr key={m.metric_key}>
                          <Table.Td>
                            <Text size="xs" fw={600}>
                              {m.label}
                            </Text>
                            <Text size="xs" c="dimmed">
                              {m.description}
                            </Text>
                          </Table.Td>
                          <Table.Td>
                            <Badge
                              size="xs"
                              color={m.epistemic_type === 'measured' ? 'green' : 'violet'}
                              variant="light"
                            >
                              {m.epistemic_type === 'measured' ? 'Measured' : 'Heuristic'}
                            </Badge>
                          </Table.Td>
                          <Table.Td>
                            {m.value === null ? (
                              <Text size="xs" c="dimmed">
                                Insufficient data
                              </Text>
                            ) : m.metric_key === 'engine_pgn_acpl' ? (
                              <Text size="xs" fw={600}>
                                {m.value.toFixed(1)} cp
                              </Text>
                            ) : (
                              <Text size="xs" fw={600}>
                                {(m.value * 100).toFixed(1)}%
                                {m.ci_low !== null && m.ci_high !== null
                                  ? ` [${(m.ci_low * 100).toFixed(0)}–${(m.ci_high * 100).toFixed(0)}%]`
                                  : ''}
                              </Text>
                            )}
                          </Table.Td>
                          <Table.Td>
                            <Text size="xs">
                              {m.numerator}/{m.denominator}
                            </Text>
                            <Badge
                              size="xs"
                              variant="dot"
                              color={m.denominator < 20 ? 'yellow' : 'teal'}
                            >
                              {m.reliability}
                            </Badge>
                          </Table.Td>
                        </Table.Tr>
                      ))}
                    </Table.Tbody>
                  </Table>
                </ScrollArea>
              </Paper>
            </Grid.Col>

            <Grid.Col span={{ base: 12, md: 5 }}>
              <Stack gap="md">
                <Paper p="md" radius="md" bg="#181d28" style={{ border: '1px solid #262f42' }}>
                  <Title order={4} mb="xs">
                    Top Openings (Bundled ECO)
                  </Title>
                  <ScrollArea h={200}>
                    <Table fz="xs" striped>
                      <Table.Thead>
                        <Table.Tr>
                          <Table.Th>ECO</Table.Th>
                          <Table.Th>Opening</Table.Th>
                          <Table.Th>Color</Table.Th>
                          <Table.Th>W/D/L</Table.Th>
                        </Table.Tr>
                      </Table.Thead>
                      <Table.Tbody>
                        {dashboard.profile_summary.top_openings.map((op, i) => (
                          <Table.Tr key={`${op.eco}-${op.color}-${i}`}>
                            <Table.Td>
                              <Badge size="xs">{op.eco}</Badge>
                            </Table.Td>
                            <Table.Td>{op.name}</Table.Td>
                            <Table.Td>{op.color}</Table.Td>
                            <Table.Td>
                              {op.wins}/{op.draws}/{op.losses}
                            </Table.Td>
                          </Table.Tr>
                        ))}
                      </Table.Tbody>
                    </Table>
                  </ScrollArea>
                </Paper>

                <Paper p="md" radius="md" bg="#181d28" style={{ border: '1px solid #262f42' }}>
                  <Title order={5} mb={6}>
                    Unavailable From PGNs (Never Invented)
                  </Title>
                  <Stack gap={6}>
                    {dashboard.profile_summary.unavailable_from_pgn.map((item) => (
                      <Text key={item} size="xs" c="dimmed">
                        • {item}
                      </Text>
                    ))}
                  </Stack>
                </Paper>
              </Stack>
            </Grid.Col>
          </Grid>
        </>
      )}
    </Stack>
  );
}
