import { Tooltip } from '@mantine/core';
import {
  IconChartBar,
  IconHome,
  IconPuzzle,
  IconSettings,
} from '@tabler/icons-react';
import type { AppRoute } from '../types';

interface LeftRailProps {
  route: AppRoute;
  onNavigate: (route: AppRoute) => void;
  hasProfile: boolean;
}

export function LeftRail({ route, onNavigate, hasProfile }: LeftRailProps) {
  const isHomeActive = route === 'home' || route === 'play' || route === 'welcome' || route === 'loading';

  return (
    <aside className="left-rail" aria-label="Primary Navigation">
      <div style={{ display: 'flex', flexDirection: 'column', gap: 12, alignItems: 'center' }}>
        <Tooltip label={hasProfile ? 'Home' : 'Welcome Setup'} position="right" withArrow>
          <button
            type="button"
            className={`rail-btn ${isHomeActive ? 'active' : ''}`}
            onClick={() => onNavigate(hasProfile ? 'home' : 'welcome')}
            aria-label="Home"
          >
            <IconHome size={20} stroke={1.8} />
          </button>
        </Tooltip>

        <Tooltip
          label={hasProfile ? 'Player Profile & Style' : 'Player Profile (set up an account first)'}
          position="right"
          withArrow
        >
          <button
            type="button"
            className={`rail-btn ${route === 'profile' ? 'active' : ''}`}
            onClick={() => onNavigate('profile')}
            disabled={!hasProfile}
            aria-label="Player Profile"
          >
            <IconChartBar size={20} stroke={1.8} />
          </button>
        </Tooltip>

        <Tooltip label="Puzzles" position="right" withArrow>
          <button
            type="button"
            className={`rail-btn ${route === 'puzzles' ? 'active' : ''}`}
            onClick={() => onNavigate('puzzles')}
            aria-label="Puzzles"
          >
            <IconPuzzle size={20} stroke={1.8} />
          </button>
        </Tooltip>
      </div>

      <div>
        <Tooltip label="Settings" position="right" withArrow>
          <button
            type="button"
            className={`rail-btn ${route === 'settings' ? 'active' : ''}`}
            onClick={() => onNavigate('settings')}
            aria-label="Settings"
          >
            <IconSettings size={20} stroke={1.8} />
          </button>
        </Tooltip>
      </div>
    </aside>
  );
}
