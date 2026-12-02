import type {
  GateSummary,
  McpApproval,
  ProjectId,
  ProjectSummary,
  RunId,
  RunSummary,
} from '@warsha/client';
import { describe, expect, it } from 'vitest';

import { bindDecisionClient, getDecidedDecisionIds, markDecisionDecided, countWaitingDecisions, selectFailedRunCards, selectWaitingDecisions } from './state';

const P1 = {
  id: 'p1' as ProjectId,
  name: 'One',
  createdAt: '2026-10-01T00:00:00Z',
  updatedAt: '2026-10-01T00:00:00Z',
} satisfies ProjectSummary;

function run(
  id: string,
  status: string,
  startedAt: string,
  projectId = 'p1',
  stage = 'gate_b'
): RunSummary {
  return {
    id: id as RunId,
    projectId: projectId as ProjectId,
    stage: stage as RunSummary['stage'],
    status,
    runMode: 'agent',
    startedAt,
    updatedAt: startedAt,
  };
}

const pendingGate = (stage: string): GateSummary =>
  ({ stage, state: { state: 'pending' } }) as unknown as GateSummary;

describe('selectFailedRunCards (5a: one failure card per project)', () => {
  it('collapses six failed runs of one project into the newest with a count', () => {
    const runs = Array.from({ length: 6 }, (_, i) =>
      run(`r${i}`, 'failed', `2026-10-0${i + 1}T00:00:00Z`)
    );
    const cards = selectFailedRunCards(runs);
    expect(cards).toHaveLength(1);
    expect(cards[0]?.run.id).toBe('r5');
    expect(cards[0]?.count).toBe(6);
  });

  it('keeps one card per project', () => {
    const cards = selectFailedRunCards([
      run('a', 'failed', '2026-10-01T00:00:00Z', 'p1'),
      run('b', 'failed', '2026-10-02T00:00:00Z', 'p2'),
    ]);
    expect(cards.map((c) => c.run.id).sort()).toEqual(['a', 'b']);
  });

  it('supersedes the old failure when a newer run of the project is not failed', () => {
    expect(
      selectFailedRunCards([
        run('old', 'failed', '2026-10-01T00:00:00Z'),
        run('new', 'running', '2026-10-02T00:00:00Z'),
      ])
    ).toEqual([]);
    expect(
      selectFailedRunCards([
        run('old', 'failed', '2026-10-01T00:00:00Z'),
        run('new', 'completed', '2026-10-02T00:00:00Z'),
      ])
    ).toEqual([]);
  });
});

describe('selectWaitingDecisions / countWaitingDecisions (5d: one selector)', () => {
  const projects = [P1];
  const gatesByRun = {
    r1: [pendingGate('gate_b')],
    r2: [pendingGate('gate_b')],
    r3: [pendingGate('gate_b')],
  };
  const mcp = [
    {
      id: 'm1',
      runId: 'r1',
      server: 's',
      tool: 't',
      role: 'coder',
      summary: '',
      requestedAt: '2026-10-03T00:00:00Z',
    },
  ] as unknown as McpApproval[];

  it('never counts failed, cancelled, completed or superseded runs', () => {
    const runs = [
      run('r1', 'failed', '2026-10-01T00:00:00Z'),
      run('r2', 'cancelled', '2026-10-01T00:00:00Z'),
      run('r3', 'superseded', '2026-10-01T00:00:00Z'),
    ];
    expect(countWaitingDecisions({ projects, runsByProject: { p1: runs }, gatesByRun })).toBe(0);
  });

  it('count equals the length of the list the page renders, MCP asks and decided items included', () => {
    const runs = [run('r1', 'awaiting_gate', '2026-10-01T00:00:00Z')];
    const input = { projects, runsByProject: { p1: runs }, gatesByRun, mcpApprovals: mcp };
    const list = selectWaitingDecisions(input);
    expect(list).toHaveLength(2);
    expect(countWaitingDecisions(input)).toBe(list.length);
    const decided = new Set([list[0]?.id ?? '']);
    expect(countWaitingDecisions({ ...input, decidedIds: decided })).toBe(1);
    expect(selectWaitingDecisions({ ...input, decidedIds: decided })).toHaveLength(1);
  });

  it('ignores a gate that is not at the run current stage', () => {
    const runs = [run('r1', 'awaiting_gate', '2026-10-01T00:00:00Z', 'p1', 'gate_a')];
    expect(countWaitingDecisions({ projects, runsByProject: { p1: runs }, gatesByRun })).toBe(0);
  });
});

it('preserves answered decisions across navigation and reloads but not a new client session', () => {
  const client = {};
  bindDecisionClient(client);
  markDecisionDecided('answered');
  bindDecisionClient(client);
  expect(getDecidedDecisionIds().has('answered')).toBe(true);
  bindDecisionClient({});
  expect(getDecidedDecisionIds().has('answered')).toBe(false);
});
