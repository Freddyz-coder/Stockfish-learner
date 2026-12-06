import { useEffect, useState } from 'react';
import { Alert, Center, Loader, Stack, Text } from '@mantine/core';
import { api } from './api';
import { LeftRail } from './components/LeftRail';
import { HomePage } from './pages/HomePage';
import { LoadingPage } from './pages/LoadingPage';
import { PlayPage } from './pages/PlayPage';
import { ProfilePage } from './pages/ProfilePage';
import { PuzzlePage } from './pages/PuzzlePage';
import { SettingsPage } from './pages/SettingsPage';
import { WelcomePage } from './pages/WelcomePage';
import type {
  AccountCheckResult,
  AppRoute,
  AppSettings,
  BootstrapPayload,
  EngineStatus,
  Platform,
} from './types';

export default function App() {
  const [bootstrap, setBootstrap] = useState<BootstrapPayload | null>(null);
  const [route, setRoute] = useState<AppRoute>('welcome');
  const [pendingAccount, setPendingAccount] = useState<AccountCheckResult | null>(null);
  const [engineStatus, setEngineStatus] = useState<EngineStatus | null>(null);
  const [bootError, setBootError] = useState<string | null>(null);

  const loadBootstrap = async (preserveRoute = false) => {
    try {
      const data = await api.getBootstrapState();
      setBootstrap(data);
      if (!preserveRoute) {
        if (data.settings.onboarding_completed && data.active_profile) {
          setRoute('home');
        } else {
          setRoute('welcome');
        }
      }
      const eng = await api.getEngineStatus();
      setEngineStatus(eng);
    } catch (err) {
      setBootError(String(err));
    }
  };

  useEffect(() => {
    void loadBootstrap(false);
  }, []);

  const refreshEngine = async () => {
    try {
      const eng = await api.getEngineStatus();
      setEngineStatus(eng);
    } catch {
      // ignore probe errors
    }
  };

  const restartEngine = async () => {
    try {
      const eng = await api.restartEngine();
      setEngineStatus(eng);
    } catch {
      // ignore restart errors
    }
  };

  const handleUpdateSettings = async (next: AppSettings) => {
    const saved = await api.saveSettings(next);
    setBootstrap((prev) => (prev ? { ...prev, settings: saved } : prev));
  };

  const handleSwitchAccount = async (platform: Platform, username: string) => {
    const acct = await api.checkPlatformAccount(platform, username);
    if (!acct.exists) {
      throw new Error(acct.message ?? 'No account found');
    }
    setPendingAccount(acct);
    setRoute('loading');
  };

  if (bootError) {
    return (
      <Center h="100vh" bg="#12151e">
        <Alert color="red" maw={480} title="Startup Error">
          <Text size="sm">{bootError}</Text>
        </Alert>
      </Center>
    );
  }

  if (!bootstrap) {
    return (
      <Center h="100vh" bg="#12151e">
        <Stack align="center" gap="sm">
          <Loader color="blue" />
          <Text size="sm" c="dimmed">
            Loading bundled ECO database & configuration...
          </Text>
        </Stack>
      </Center>
    );
  }

  const hasProfile = Boolean(bootstrap.active_profile);

  return (
    <div className="app-shell">
      <LeftRail
        route={route}
        onNavigate={(next) => setRoute(next)}
        hasProfile={hasProfile}
      />

      <main className="main-content">
        {route === 'welcome' && (
          <WelcomePage
            initialPlatform={bootstrap.settings.active_platform}
            initialUsername={bootstrap.settings.active_username}
            onConfirm={(account) => {
              setPendingAccount(account);
              setRoute('loading');
            }}
          />
        )}

        {route === 'loading' && pendingAccount && (
          <LoadingPage
            account={pendingAccount}
            onFinished={async () => {
              await loadBootstrap(true);
              setRoute('home');
            }}
            onCancelBack={() => setRoute(hasProfile ? 'settings' : 'welcome')}
          />
        )}

        {route === 'home' && (
          <HomePage
            activeProfile={bootstrap.active_profile}
            engineStatus={engineStatus}
            onNavigate={setRoute}
          />
        )}

        {route === 'play' && (
          <PlayPage
            settings={bootstrap.settings}
            engineStatus={engineStatus}
            activeProfile={bootstrap.active_profile}
            hasActiveModel={Boolean(bootstrap.active_model)}
            onNavigate={setRoute}
            onUpdateSettings={handleUpdateSettings}
            onRefreshEngine={refreshEngine}
            onProfileSwitchedOrCreated={() => loadBootstrap(true)}
          />
        )}

        {route === 'puzzles' && (
          <PuzzlePage
            settings={bootstrap.settings}
            paths={bootstrap.paths}
            onNavigate={setRoute}
          />
        )}

        {route === 'profile' && (
          <ProfilePage activeProfile={bootstrap.active_profile} />
        )}

        {route === 'settings' && (
          <SettingsPage
            settings={bootstrap.settings}
            paths={bootstrap.paths}
            engineStatus={engineStatus}
            activeProfile={bootstrap.active_profile}
            ecoEntriesCount={bootstrap.eco_entries_count}
            noticeText={bootstrap.notice_text}
            onUpdateSettings={handleUpdateSettings}
            onRefreshEngine={refreshEngine}
            onRestartEngine={restartEngine}
            onSwitchAccount={handleSwitchAccount}
            onRetrainActive={async () => {
              if (!bootstrap.active_profile) return;
              await api.retrainProfileModel(bootstrap.active_profile.id);
              await loadBootstrap(true);
            }}
          />
        )}
      </main>
    </div>
  );
}
