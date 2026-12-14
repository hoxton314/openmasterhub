// In-memory V2 client shared by tests and the opt-in daemon exercise.
export function fixture() {
  const rows = [
    { id: 'build', title: 'PRIVATE prompt', time: { created: 2 }, outcome: 'succeeded' },
    { id: 'task', parentID: 'build' },
    { id: 'nested', parentID: 'task' },
    { id: 'review', time: { created: 1 } },
  ];
  const forms = [{ sessionID: 'nested', choices: ['PRIVATE choice'] }];
  const permissions = [{ sessionID: 'task', id: 'PRIVATE permission' }];
  const active = { task: { type: 'running' }, review: { type: 'running' } };
  const location = { directory: '/PRIVATE' };
  const client = {
    session: {
      list: async input => input.cursor
        ? { data: rows.slice(1), cursor: {} }
        : { data: rows.slice(0, 1), cursor: { next: 'page2' } },
      active: async () => active,
    },
    debug: { location: { list: async () => [location] } },
    form: { list: async () => ({ data: forms }) },
    permission: { request: { list: async () => ({ data: permissions }) } },
  };
  return { client, rows, forms, permissions, active };
}
