-- Sona : comptes temporaires (« Essayer sans compte »).
--
--  * supprimés dès que la personne quitte Sona, sinon 24 h après sa dernière activité ;
--  * comptés de façon anonyme (créés, devenus de vrais comptes, partis, expirés) : ces chiffres survivent
--    à la suppression du compte et ne contiennent ni identifiant, ni pseudo, ni adresse ;
--  * distingués des vrais comptes dans le panneau d'administration.
--
-- Peut être relancée sans risque. À appliquer AVANT de mettre à jour le site et sona-accounts.

-- ── Compteur anonyme ─────────────────────────────────────────────────────

-- Un jour et un type, rien d'autre : impossible de remonter à quelqu'un.
create table if not exists private.guest_events (
  id bigint generated always as identity primary key,
  -- created : essai commencé · converted : compte créé · left : parti de lui-même
  -- expired : inactif · removed : supprimé autrement (par un admin)
  kind text not null check (kind in ('created', 'converted', 'left', 'expired', 'removed')),
  day date not null default current_date
);
create index if not exists guest_events_day_idx on private.guest_events (day, kind);
alter table private.guest_events enable row level security;

-- Compter ne doit jamais empêcher de s'inscrire ou de partir : une erreur est signalée, pas propagée.
create or replace function private.count_guest() returns trigger
language plpgsql security definer set search_path = '' as $$
begin
  insert into private.guest_events (kind) values (case tg_op
    when 'INSERT' then 'created'
    when 'UPDATE' then 'converted'
    else coalesce(nullif(current_setting('sona.guest_end', true), ''), 'removed') end);
  return null;
exception when others then
  raise warning 'guest_events : %', sqlerrm;
  return null;
end $$;

create or replace trigger sona_guest_created after insert on auth.users
  for each row when (new.is_anonymous) execute function private.count_guest();
create or replace trigger sona_guest_converted after update on auth.users
  for each row when (old.is_anonymous and not new.is_anonymous) execute function private.count_guest();
create or replace trigger sona_guest_deleted after delete on auth.users
  for each row when (old.is_anonymous) execute function private.count_guest();

-- Invités déjà là : comptés à leur date de création (une seule fois). Les anciens invités supprimés ou
-- devenus de vrais comptes n'ont laissé aucune trace : ils ne peuvent pas être comptés.
insert into private.guest_events (kind, day)
select 'created', u.created_at::date from auth.users u
where u.is_anonymous and not exists (select 1 from private.guest_events);

-- ── Dernière activité et suppression ─────────────────────────────────────

-- Le signe de vie le plus récent. `last_sign_in_at` ne bouge pas quand le jeton est renouvelé : on regarde
-- donc aussi les requêtes faites à Sona (last_seen_at), les sessions, et un e-mail de confirmation en attente.
create or replace function private.guest_last_active(p_user uuid) returns timestamptz
language sql stable security definer set search_path = '' as $$
  select greatest(u.created_at, u.last_sign_in_at, u.email_change_sent_at, p.last_seen_at,
                  (select max(greatest(s.created_at, s.updated_at, s.refreshed_at at time zone 'utc')) from auth.sessions s where s.user_id = u.id))
  from auth.users u left join public.profiles p on p.id = u.id where u.id = p_user
$$;

-- Un compte temporaire, et seulement cela : jamais un compte avec une adresse ou un rôle dans l'équipe.
create or replace function private.is_disposable_guest(p_user uuid) returns boolean
language sql stable security definer set search_path = '' as $$
  select exists (select 1 from auth.users u left join public.profiles p on p.id = u.id
                 where u.id = p_user and u.is_anonymous and coalesce(u.email, '') = '' and coalesce(p.role, 'user') = 'user')
$$;

create or replace function public.service_inactive_guests(p_hours int) returns uuid[]
language plpgsql stable security definer set search_path = '' as $$
begin
  perform private.only_service();
  return coalesce((select array_agg(g.id) from (
    select u.id from auth.users u
    where u.is_anonymous and u.created_at < now() - make_interval(hours => p_hours)
      and private.is_disposable_guest(u.id)
      and private.guest_last_active(u.id) < now() - make_interval(hours => p_hours)
    order by u.created_at limit 500) g), '{}');
end $$;

-- L'ancienne liste (sona-accounts pas encore mis à jour) suit la même règle d'activité.
create or replace function public.service_expired_guests(p_days int default 30) returns uuid[]
language plpgsql stable security definer set search_path = '' as $$
begin
  perform private.only_service();
  return public.service_inactive_guests(p_days * 24);
end $$;

-- Réserve la ligne jusqu'à la fin de la transaction et revérifie tout : pendant qu'on efface sa musique, un
-- invité ne peut pas devenir un vrai compte. `p_hours` null : la personne part elle-même.
create or replace function public.service_lock_guest(p_user uuid, p_hours int default null) returns boolean
language plpgsql security definer set search_path = '' as $$
begin
  perform private.only_service();
  perform 1 from auth.users u where u.id = p_user for update;
  return private.is_disposable_guest(p_user)
     and (p_hours is null or private.guest_last_active(p_user) < now() - make_interval(hours => p_hours));
end $$;

-- p_kind : left | expired. Renvoie faux (sans rien supprimer) si ce n'est pas un compte temporaire.
create or replace function public.service_delete_guest(p_user uuid, p_kind text) returns boolean
language plpgsql security definer set search_path = '' as $$
declare
  v_done boolean;
begin
  perform private.only_service();
  if p_kind not in ('left', 'expired') then raise exception 'bad_kind' using errcode = '22023'; end if;
  if not private.is_disposable_guest(p_user) then return false; end if;
  perform set_config('sona.guest_end', p_kind, true);
  delete from auth.users u where u.id = p_user and u.is_anonymous;
  v_done := found;
  perform set_config('sona.guest_end', '', true);
  return v_done;
end $$;

-- ── Panneau d'administration ─────────────────────────────────────────────

create or replace function private.guest_stats() returns jsonb
language sql stable security definer set search_path = '' as $$
  select jsonb_build_object(
      'current', (select count(*) from auth.users u where u.is_anonymous),
      'created', count(*) filter (where e.kind = 'created'),
      'converted', count(*) filter (where e.kind = 'converted'),
      'left', count(*) filter (where e.kind = 'left'),
      'expired', count(*) filter (where e.kind = 'expired'),
      'removed', count(*) filter (where e.kind = 'removed'),
      'per_day', (select jsonb_agg(jsonb_build_object('day', d.day, 'created', coalesce(c.created, 0), 'converted', coalesce(c.converted, 0)) order by d.day)
                  from (select generate_series(current_date - 13, current_date, interval '1 day')::date as day) d
                  left join (select x.day, count(*) filter (where x.kind = 'created') as created, count(*) filter (where x.kind = 'converted') as converted
                             from private.guest_events x where x.day > current_date - 14 group by x.day) c on c.day = d.day))
    from private.guest_events e
$$;

create or replace function public.admin_guest_stats() returns jsonb
language plpgsql stable security definer set search_path = '' as $$
begin
  if not public.is_staff() then raise exception 'forbidden' using errcode = '42501'; end if;
  return private.guest_stats();
end $$;

-- Comptes, actifs et inscrits : les invités n'y sont plus mélangés (ils ont leurs propres chiffres).
create or replace function public.admin_dashboard() returns jsonb
language plpgsql stable security definer set search_path = '' as $$
begin
  if not public.is_staff() then raise exception 'forbidden' using errcode = '42501'; end if;
  return (
    with members as (
      select p.created_at, p.last_seen_at from public.profiles p join auth.users u on u.id = p.id where not u.is_anonymous
    )
    select jsonb_build_object(
      'signups_per_day', coalesce((
        select jsonb_agg(jsonb_build_object('day', d.day, 'count', coalesce(c.n, 0)) order by d.day)
        from (select generate_series(current_date - 13, current_date, interval '1 day')::date as day) d
        left join (select m.created_at::date as day, count(*) n from members m
                   where m.created_at > current_date - 14 group by 1) c on c.day = d.day), '[]'::jsonb),
      'active_24h', (select count(*) from members where last_seen_at > now() - interval '24 hours'),
      'active_7d', (select count(*) from members where last_seen_at > now() - interval '7 days'),
      'total_users', (select count(*) from members),
      'open_reports', (select count(*) from public.reports where status in ('open', 'in_progress')),
      'open_appeals', (select count(*) from public.appeals where status = 'open'),
      'banned', (select count(*) from public.profiles where status = 'banned'),
      'suspended', (select count(*) from public.profiles where status = 'suspended' and (status_until is null or status_until > now())),
      'quarantined', (select count(*) from public.profiles where status = 'quarantined')));
end $$;

-- Même recherche, plus : p_guest (vrai : invités seulement ; faux : vrais comptes ; null : tous) et is_guest.
drop function if exists public.admin_list_users(text, text, text, text, timestamptz, int, int);
drop function if exists public.admin_list_users(text, text, text, text, timestamptz, int, int, boolean);
create function public.admin_list_users(
  p_search text default null, p_role text default null, p_status text default null,
  p_provider text default null, p_since timestamptz default null, p_limit int default 25, p_offset int default 0,
  p_guest boolean default null
) returns table (
  id uuid, username text, email text, avatar_url text, role public.user_role, status public.account_status,
  created_at timestamptz, last_seen_at timestamptz, providers text[], total bigint, is_guest boolean
)
language plpgsql stable security definer set search_path = '' as $$
declare
  v_admin boolean := public.is_admin();
  v_search text := nullif(btrim(coalesce(p_search, '')), '');
begin
  if not public.is_staff() then raise exception 'forbidden' using errcode = '42501'; end if;
  return query
  with filtered as (
    select p.id, p.username, u.email, p.avatar_url, p.role, p.status, p.created_at, p.last_seen_at, u.is_anonymous as is_guest,
           coalesce((select array_agg(i.provider order by i.provider) from auth.identities i where i.user_id = p.id), '{}') as providers
    from public.profiles p join auth.users u on u.id = p.id
    where (v_search is null or p.username ilike '%' || replace(replace(v_search, '%', ''), '_', '\_') || '%'
           or u.email ilike '%' || replace(v_search, '%', '') || '%' or p.id::text = v_search)
      and (p_role is null or p.role::text = p_role)
      and (p_status is null or p.status::text = p_status)
      and (p_since is null or p.created_at >= p_since)
      and (p_guest is null or u.is_anonymous = p_guest)
      and (p_provider is null or exists (select 1 from auth.identities i where i.user_id = p.id and i.provider = p_provider))
  )
  select f.id, f.username, case when v_admin then f.email::text else private.mask_email(f.email::text) end,
         f.avatar_url, f.role, f.status, f.created_at, f.last_seen_at, f.providers::text[], count(*) over (), f.is_guest
  from filtered f order by f.created_at desc
  limit least(greatest(p_limit, 1), 100) offset greatest(p_offset, 0);
end $$;

create or replace function public.admin_user_detail(p_user uuid) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  v_admin boolean := public.is_admin();
begin
  if not public.is_staff() then raise exception 'forbidden' using errcode = '42501'; end if;
  return (
    select jsonb_build_object(
      'profile', to_jsonb(p) - 'friend_code',
      'is_guest', u.is_anonymous,
      'email', case when v_admin then u.email else private.mask_email(u.email) end,
      'providers', coalesce((select jsonb_agg(i.provider) from auth.identities i where i.user_id = p.id), '[]'),
      'last_sign_in_at', u.last_sign_in_at,
      'sanctions', coalesce((select jsonb_agg(to_jsonb(s) order by s.created_at desc) from public.sanctions s where s.user_id = p.id), '[]'),
      'reports_received', (select count(*) from public.reports r where r.target_user_id = p.id),
      'reports_made', (select count(*) from public.reports r where r.reporter_id = p.id),
      'friends', (select count(*) from public.friendships f where p.id in (f.requester_id, f.addressee_id) and f.status = 'accepted'),
      'audit', coalesce((select jsonb_agg(to_jsonb(a) order by a.at desc) from
                          (select * from public.audit_log l where l.target_user_id = p.id order by l.at desc limit 20) a), '[]'))
    from public.profiles p join auth.users u on u.id = p.id where p.id = p_user);
end $$;

-- ── Droits ───────────────────────────────────────────────────────────────

revoke all on function private.count_guest(), private.guest_stats(), private.guest_last_active(uuid), private.is_disposable_guest(uuid) from public, anon, authenticated;
revoke all on function public.service_inactive_guests(int), public.service_expired_guests(int), public.service_lock_guest(uuid, int),
  public.service_delete_guest(uuid, text) from public, anon, authenticated;
grant execute on function public.service_inactive_guests(int), public.service_expired_guests(int), public.service_lock_guest(uuid, int),
  public.service_delete_guest(uuid, text) to service_role;
revoke all on function public.admin_guest_stats(), public.admin_dashboard(), public.admin_user_detail(uuid),
  public.admin_list_users(text, text, text, text, timestamptz, int, int, boolean) from public, anon;
grant execute on function public.admin_guest_stats(), public.admin_dashboard(), public.admin_user_detail(uuid),
  public.admin_list_users(text, text, text, text, timestamptz, int, int, boolean) to authenticated, service_role;

-- L'API de Supabase relit la liste des fonctions tout de suite.
notify pgrst, 'reload schema';
