-- Sona : un panneau par rôle. À lancer APRÈS 20261224000300_role_community.sql.
--
--  admin       tout ;
--  modérateur  tableau de bord, comptes, signalements, contestations, contenu, idées et avis, équipe ;
--  community   (community manager) son tableau de bord, l'équipe (dont les annonces à proposer), les idées et avis,
--              les signalements : lire, annoter, avertir, masquer, transmettre à un modérateur.
--              Ni liste des comptes, ni e-mail, ni suspension, ni bannissement, ni contestation, ni journal.
--
-- `is_staff()` ne change pas (modérateur ou admin) : tout ce qui l'utilise reste fermé au community manager.
-- Ce qui lui est ouvert l'est ici, une fonction à la fois, avec `is_team()`.

-- ── Rangs ────────────────────────────────────────────────────────────────

create or replace function private.rank(p_role public.user_role) returns int
language sql immutable set search_path = '' as $$
  select case p_role when 'admin' then 4 when 'moderator' then 3 when 'community' then 2 else 1 end
$$;

create or replace function private.require_above(p_actor uuid, p_actor_role public.user_role, p_target uuid) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_target_role public.user_role;
begin
  if p_actor = p_target then raise exception 'cannot_target_self' using errcode = '42501'; end if;
  select role into v_target_role from public.profiles where id = p_target;
  if v_target_role is null then raise exception 'user_not_found' using errcode = 'P0002'; end if;
  -- L'équipe ne se sanctionne pas entre elle : seul un admin agit sur un membre.
  if v_target_role <> 'user' and p_actor_role <> 'admin' or private.rank(p_actor_role) <= private.rank(v_target_role) then
    raise exception 'target_rank_too_high' using errcode = '42501';
  end if;
end $$;

-- Toute l'équipe : community manager, modérateur ou admin.
create or replace function public.is_team() returns boolean
language sql stable security definer set search_path = '' as $$
  select coalesce(private.effective_status(auth.uid()) = 'active'
                  and private.role_of(auth.uid()) in ('community', 'moderator', 'admin'), false)
$$;

create or replace function private.require_team() returns uuid
language plpgsql stable security definer set search_path = '' as $$
begin
  if not public.is_team() then raise exception 'forbidden' using errcode = '42501'; end if;
  return auth.uid();
end $$;

-- ── Espace d'équipe ──────────────────────────────────────────────────────

create or replace function public.team_members() returns table (id uuid, username text, role public.user_role)
language plpgsql stable security definer set search_path = '' as $$
begin
  if not public.is_team() then raise exception 'forbidden' using errcode = '42501'; end if;
  return query
    select p.id, p.username::text, p.role from public.profiles p
    where p.role in ('community', 'moderator', 'admin') and p.status = 'active'
    order by p.role desc, p.username;
end $$;

create or replace function public.team_list() returns table (
  id uuid, from_id uuid, from_name text, to_id uuid, to_name text, kind text,
  title text, body text, url text, due_on date, done_at timestamptz, created_at timestamptz
)
language plpgsql stable security definer set search_path = '' as $$
begin
  if not public.is_team() then raise exception 'forbidden' using errcode = '42501'; end if;
  return query
    select t.id, t.from_id, f.username::text, t.to_id, r.username::text, t.kind,
           t.title, t.body, t.url, t.due_on, t.done_at, t.created_at
    from public.team_items t
    join public.profiles f on f.id = t.from_id
    join public.profiles r on r.id = t.to_id
    where public.is_admin() or auth.uid() in (t.from_id, t.to_id)
    order by (t.done_at is not null), t.created_at desc
    limit 200;
end $$;

create or replace function public.team_add(p_to uuid, p_kind text, p_title text, p_body text default '', p_url text default null, p_due date default null)
returns uuid
language plpgsql security definer set search_path = '' as $$
declare
  v_id uuid;
begin
  if not public.is_team() then raise exception 'forbidden' using errcode = '42501'; end if;
  if not exists (select 1 from public.profiles p where p.id = p_to and p.role in ('community', 'moderator', 'admin') and p.status = 'active') then
    raise exception 'recipient_not_staff' using errcode = '22023';
  end if;
  insert into public.team_items (from_id, to_id, kind, title, body, url, due_on)
  values (auth.uid(), p_to, p_kind, btrim(p_title), coalesce(btrim(p_body), ''), nullif(btrim(p_url), ''), p_due)
  returning id into v_id;
  return v_id;
end $$;

create or replace function public.team_done(p_id uuid, p_done boolean) returns void
language plpgsql security definer set search_path = '' as $$
begin
  if not public.is_team() then raise exception 'forbidden' using errcode = '42501'; end if;
  update public.team_items set done_at = case when p_done then now() end
   where id = p_id and (public.is_admin() or to_id = auth.uid());
  if not found then raise exception 'forbidden' using errcode = '42501'; end if;
end $$;

create or replace function public.team_delete(p_id uuid) returns void
language plpgsql security definer set search_path = '' as $$
begin
  if not public.is_team() then raise exception 'forbidden' using errcode = '42501'; end if;
  delete from public.team_items where id = p_id and (public.is_admin() or from_id = auth.uid());
  if not found then raise exception 'forbidden' using errcode = '42501'; end if;
end $$;

-- ── Idées et avis ────────────────────────────────────────────────────────

create or replace function public.idea_get(p_id uuid) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  v_me uuid := private.require_reader();
  i public.ideas;
begin
  select * into i from public.ideas where id = p_id;
  if not found or not (private.content_visible(v_me, i.author_id, i.hidden, i.anonymous) or public.is_team()) then return null; end if;
  return private.idea_json(i, v_me) || jsonb_build_object('thread', coalesce((
    select jsonb_agg(jsonb_build_object(
      'id', c.id, 'body', c.body, 'anonymous', c.anonymous, 'hidden', c.hidden, 'created_at', c.created_at,
      'author', case when c.anonymous then null else private.public_author(c.author_id) end,
      'mine', c.author_id = v_me,
      -- « Auteur de l'idée » seulement si les deux sont signés ou les deux anonymes : sinon l'un trahirait l'autre.
      'op', c.author_id = i.author_id and c.anonymous = i.anonymous) order by c.created_at)
    from public.idea_comments c
    where c.idea_id = i.id and private.content_visible(v_me, c.author_id, c.hidden, c.anonymous)), '[]'));
end $$;

create or replace function public.staff_idea_status(p_id uuid, p_status text, p_official text) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_me uuid := private.require_team();
  v_official text := nullif(private.clean_text(p_official), '');
  i public.ideas;
begin
  if p_status not in ('new', 'review', 'planned', 'done', 'refused') then raise exception 'bad_status' using errcode = '22023'; end if;
  if char_length(v_official) > 1000 then raise exception 'too_long' using errcode = '22023'; end if;
  select * into i from public.ideas where id = p_id for update;
  if not found then raise exception 'not_found' using errcode = 'P0002'; end if;
  if i.status = p_status and i.official is not distinct from v_official then return; end if;
  update public.ideas set status = p_status, official = v_official,
         official_at = case when v_official is null then null when i.official is distinct from v_official then now() else i.official_at end
   where id = p_id;
  if i.author_id <> v_me then
    perform private.notify(i.author_id, 'idea_status', jsonb_build_object(
      'idea_id', i.id, 'title', i.title, 'status', p_status, 'replied', v_official is not null and i.official is distinct from v_official));
  end if;
  perform private.audit(v_me, 'idea.status', null, 'idea', p_id::text, p_status);
end $$;

-- L'auteur d'un contenu anonyme n'est connu que des modérateurs et des admins.
create or replace function public.staff_content(p_kind text, p_id uuid) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
begin
  perform private.require_team();
  if p_kind = 'idea' then
    return (select jsonb_build_object('id', id, 'kind', p_kind, 'title', title, 'text', body, 'hidden', hidden, 'anonymous', anonymous,
              'author_id', case when anonymous and not public.is_staff() then null else author_id end, 'author', case when anonymous then null else private.public_author(author_id) end, 'idea_id', id)
            from public.ideas where id = p_id);
  elsif p_kind = 'idea_comment' then
    return (select jsonb_build_object('id', id, 'kind', p_kind, 'title', null, 'text', body, 'hidden', hidden, 'anonymous', anonymous,
              'author_id', case when anonymous and not public.is_staff() then null else author_id end, 'author', case when anonymous then null else private.public_author(author_id) end, 'idea_id', idea_id)
            from public.idea_comments where id = p_id);
  elsif p_kind = 'review' then
    return (select jsonb_build_object('id', id, 'kind', p_kind, 'title', title || ' — ' || artist, 'text', body, 'rating', rating, 'hidden', hidden,
              'anonymous', false, 'author_id', author_id, 'author', private.public_author(author_id), 'idea_id', null)
            from public.track_reviews where id = p_id);
  end if;
  return null;
end $$;

create or replace function public.staff_community(p_view text) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  v_me uuid := private.require_team();
begin
  if p_view = 'triage' then
    return coalesce((select jsonb_agg(private.idea_json(t.idea, v_me) order by t.votes desc, t.created_at desc) from (
      select i as idea, i.created_at, (select count(*) from public.idea_votes v where v.idea_id = i.id) as votes
      from public.ideas i where i.status = 'new' and not i.hidden order by votes desc, i.created_at desc limit 100) t), '[]');
  elsif p_view = 'hidden' then
    return coalesce((select jsonb_agg(public.staff_content(h.kind, h.id) order by h.created_at desc) from (
      select 'idea' as kind, id, created_at from public.ideas where hidden
      union all select 'idea_comment', id, created_at from public.idea_comments where hidden
      union all select 'review', id, created_at from public.track_reviews where hidden
      order by created_at desc limit 100) h), '[]');
  elsif p_view = 'reviews' then
    return coalesce((select jsonb_agg(public.staff_content('review', r.id) order by r.updated_at desc) from (
      select id, updated_at from public.track_reviews where body is not null and not hidden order by updated_at desc limit 100) r), '[]');
  end if;
  return '[]'::jsonb;
end $$;

create or replace function public.staff_content_action(p_kind text, p_id uuid, p_action text, p_reason text) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_me uuid := private.require_team();
  v_reason text := private.require_reason(p_reason);
  v_table text := case p_kind when 'idea' then 'ideas' when 'idea_comment' then 'idea_comments' when 'review' then 'track_reviews' end;
  v_count int;
begin
  if v_table is null or p_action not in ('hide', 'restore', 'delete') then raise exception 'bad_action' using errcode = '22023'; end if;
  -- Supprimer est définitif : réservé aux modérateurs et aux admins.
  if p_action = 'delete' then
    perform private.require_staff();
    execute format('delete from public.%I where id = $1', v_table) using p_id;
  else
    execute format('update public.%I set hidden = $2 where id = $1', v_table) using p_id, p_action = 'hide';
  end if;
  get diagnostics v_count = row_count;
  if v_count = 0 then raise exception 'not_found' using errcode = 'P0002'; end if;
  perform private.audit(v_me, 'community.' || p_action, null, p_kind, p_id::text, v_reason);
end $$;

-- ── Signalements ─────────────────────────────────────────────────────────

alter table public.reports add column if not exists escalated_at timestamptz;

-- La personne visée, même si son contenu est anonyme : ne sort jamais vers le community manager.
create or replace function private.report_author(p_report uuid) returns uuid
language sql stable security definer set search_path = '' as $$
  select coalesce(r.target_user_id,
      (select i.author_id from public.ideas i where r.target_type = 'idea' and i.id::text = r.target_ref),
      (select c.author_id from public.idea_comments c where r.target_type = 'idea_comment' and c.id::text = r.target_ref),
      (select v.author_id from public.track_reviews v where r.target_type = 'review' and v.id::text = r.target_ref))
  from public.reports r where r.id = p_report
$$;

-- Ce que le community manager voit d'un signalement : ni la personne qui a signalé, ni l'auteur d'un contenu anonyme,
-- ni les signalements qui le visent.
create or replace function public.community_reports(p_status text default 'todo') returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  v_me uuid := private.require_team();
begin
  return coalesce((select jsonb_agg(jsonb_build_object(
      'id', r.id, 'target_type', r.target_type, 'target_ref', r.target_ref, 'reason', r.reason, 'details', r.details, 'snapshot', r.snapshot,
      'status', r.status, 'resolution', r.resolution, 'assigned_to', r.assigned_to, 'created_at', r.created_at, 'escalated_at', r.escalated_at,
      'target', (select jsonb_build_object('id', p.id, 'username', p.username, 'avatar_url', p.avatar_url, 'status', p.status) from public.profiles p where p.id = r.target_user_id),
      'can_warn', r.target_type <> 'playlist' and coalesce(private.role_of(private.report_author(r.id)) = 'user', false),
      'notes', coalesce((select jsonb_agg(jsonb_build_object('note', n.note, 'created_at', n.created_at) order by n.created_at)
                         from public.report_notes n where n.report_id = r.id), '[]')) order by r.created_at desc)
    from (select * from public.reports x
          where (p_status = '' or p_status is null or x.status = p_status or p_status = 'todo' and x.status in ('open', 'in_progress'))
            and private.report_author(x.id) is distinct from v_me
          order by x.created_at desc limit 50) r), '[]');
end $$;

create or replace function public.staff_update_report(p_actor uuid, p_report uuid, p_status text, p_assigned uuid, p_resolution text, p_note text default null) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_reporter uuid;
  v_old text;
begin
  perform private.only_service();
  perform private.require_actor(p_actor, 'community');
  if p_status not in ('open', 'in_progress', 'resolved', 'dismissed') then raise exception 'bad_status' using errcode = '22023'; end if;
  select reporter_id, status into v_reporter, v_old from public.reports where id = p_report;
  if not found then raise exception 'report_not_found' using errcode = 'P0002'; end if;
  -- Community manager : prendre en charge et annoter. Clore, rouvrir ou assigner à un autre revient à un modérateur.
  if private.role_of(p_actor) = 'community' and (
       (p_status <> v_old and not (v_old = 'open' and p_status = 'in_progress'))
       or p_resolution is not null or p_assigned is distinct from (case when p_assigned is null then null else p_actor end)) then
    raise exception 'forbidden' using errcode = '42501';
  end if;
  update public.reports
     set status = p_status, assigned_to = coalesce(p_assigned, assigned_to), resolution = coalesce(p_resolution, resolution),
         updated_at = now(),
         resolved_at = case when p_status not in ('resolved', 'dismissed') then null
                            when status = p_status then resolved_at
                            else now() end
   where id = p_report;
  if p_note is not null and btrim(p_note) <> '' then
    insert into public.report_notes (report_id, author_id, note) values (p_report, p_actor, btrim(p_note));
  end if;
  -- Le signalant est prévenu, sans détail sur la sanction éventuelle.
  if v_reporter is not null and p_status in ('resolved', 'dismissed') and v_old not in ('resolved', 'dismissed') then
    perform private.notify(v_reporter, 'report_update', jsonb_build_object('report_id', p_report, 'status', p_status));
  end if;
  perform private.audit(p_actor, 'report.' || p_status, null, 'report', p_report::text, coalesce(p_resolution, 'traitement du signalement'));
end $$;

-- Avertir depuis un signalement, sans recevoir l'identité de l'auteur. Clôt le signalement, comme toute sanction.
create or replace function public.staff_warn_report(p_actor uuid, p_report uuid, p_reason text) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_reason text := private.require_reason(p_reason);
  v_role public.user_role;
  v_target uuid;
  v_reporter uuid;
  v_id uuid;
begin
  perform private.only_service();
  v_role := private.require_actor(p_actor, 'community');
  select reporter_id into v_reporter from public.reports
   where id = p_report and status in ('open', 'in_progress') and target_type <> 'playlist' for update;
  if not found then raise exception 'report_not_found' using errcode = 'P0002'; end if;
  v_target := private.report_author(p_report);
  if v_target is null then raise exception 'user_not_found' using errcode = 'P0002'; end if;
  perform private.require_above(p_actor, v_role, v_target);
  insert into public.sanctions (user_id, kind, reason, created_by, report_id) values (v_target, 'warning', v_reason, p_actor, p_report) returning id into v_id;
  perform private.notify(v_target, 'warning', jsonb_build_object('sanction_id', v_id, 'reason', v_reason));
  update public.reports set status = 'resolved', resolved_at = now(), updated_at = now(), resolution = coalesce(resolution, 'sanction:warning') where id = p_report;
  if v_reporter is not null then
    perform private.notify(v_reporter, 'report_update', jsonb_build_object('report_id', p_report, 'status', 'resolved'));
  end if;
  perform private.audit(p_actor, 'sanction.warning', v_target, 'user', v_target::text, v_reason, jsonb_build_object('sanction_id', v_id, 'report_id', p_report));
end $$;

-- Transmettre à un modérateur : le signalement redevient libre, marqué, avec le motif en note.
create or replace function public.staff_escalate_report(p_actor uuid, p_report uuid, p_reason text) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_reason text := private.require_reason(p_reason);
begin
  perform private.only_service();
  perform private.require_actor(p_actor, 'community');
  update public.reports set escalated_at = now(), assigned_to = null, status = 'open', updated_at = now()
   where id = p_report and status in ('open', 'in_progress');
  if not found then raise exception 'report_not_found' using errcode = 'P0002'; end if;
  insert into public.report_notes (report_id, author_id, note) values (p_report, p_actor, 'Transmis à un modérateur : ' || v_reason);
  perform private.alert('report_escalated', jsonb_build_object('report_id', p_report));
  perform private.audit(p_actor, 'report.escalate', null, 'report', p_report::text, v_reason);
end $$;

create or replace function public.admin_audit(p_actor uuid, p_action text, p_target uuid, p_type text, p_ref text, p_reason text, p_details jsonb default '{}') returns void
language plpgsql security definer set search_path = '' as $$
begin
  perform private.only_service();
  -- Community manager : seulement masquer une playlist qui a été signalée.
  if private.role_of(p_actor) = 'community' and p_action = 'content.hide' and p_type = 'playlist' and exists (
       select 1 from public.reports r where r.target_type = 'playlist' and r.target_user_id = p_target and r.target_ref = p_ref) then
    perform private.require_actor(p_actor, 'community');
  else
    perform private.require_actor(p_actor, 'moderator');
  end if;
  perform private.audit(p_actor, p_action, p_target, p_type, p_ref, private.require_reason(p_reason), p_details);
end $$;

-- ── Tableau de bord du community manager ─────────────────────────────────

create or replace function public.community_dashboard() returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  v_me uuid := private.require_team();
begin
  return jsonb_build_object(
    'open_reports', (select count(*) from public.reports r where r.status in ('open', 'in_progress') and private.report_author(r.id) is distinct from v_me),
    'new_ideas', (select count(*) from public.ideas where status = 'new' and not hidden),
    'tasks', (select count(*) from public.team_items where to_id = v_me and done_at is null),
    'members', (select count(*) from auth.users where not is_anonymous),
    'new_members_7d', (select count(*) from auth.users where not is_anonymous and created_at > now() - interval '7 days'),
    'ideas', (select count(*) from public.ideas where not hidden),
    'reviews_7d', (select count(*) from public.track_reviews where not hidden and updated_at > now() - interval '7 days'),
    'guests', private.guest_stats());
end $$;

-- ── Droits ───────────────────────────────────────────────────────────────

revoke all on function private.require_team(), private.report_author(uuid) from public, anon, authenticated;
revoke all on function public.staff_warn_report(uuid, uuid, text), public.staff_escalate_report(uuid, uuid, text) from public, anon, authenticated;
grant execute on function public.staff_warn_report(uuid, uuid, text), public.staff_escalate_report(uuid, uuid, text) to service_role;
revoke all on function public.is_team(), public.community_reports(text), public.community_dashboard() from public, anon;
grant execute on function public.is_team(), public.community_reports(text), public.community_dashboard() to authenticated, service_role;

-- ── RTKW, community manager de Sona ──────────────────────────────────────
-- Exactement un compte de ce pseudo (majuscules ignorées), vrai et actif ; un admin n'est jamais rétrogradé.

do $$
declare
  v_ids uuid[];
  v_old public.user_role;
begin
  select array_agg(p.id) into v_ids from public.profiles p join auth.users u on u.id = p.id
   where lower(p.username) = 'rtkw' and p.status = 'active' and not u.is_anonymous;
  if coalesce(cardinality(v_ids), 0) <> 1 then
    raise notice 'RTKW : % compte(s) trouvé(s), rien n''est changé. Donne le rôle depuis le panneau.', coalesce(cardinality(v_ids), 0);
    return;
  end if;
  select role into v_old from public.profiles where id = v_ids[1];
  if v_old in ('admin', 'community') then
    raise notice 'RTKW : déjà %, rien n''est changé.', v_old;
    return;
  end if;
  update public.profiles set role = 'community' where id = v_ids[1];
  perform private.audit(null, 'role.set', v_ids[1], 'user', v_ids[1]::text, 'Community manager de Sona', jsonb_build_object('from', v_old, 'to', 'community'));
end $$;

notify pgrst, 'reload schema';

-- L'éditeur SQL affiche ce résultat : l'équipe telle qu'elle est maintenant (RTKW doit y être en « community »).
select username, role from public.profiles where role <> 'user' order by role desc, username;
