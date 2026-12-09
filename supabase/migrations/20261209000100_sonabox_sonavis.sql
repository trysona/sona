-- SonaBox (boîte à idées) et Sonavis (notes et avis sur les titres).
--
-- Même politique que le reste : aucune table lisible ni écrivable par le client, tout passe par des
-- fonctions SECURITY DEFINER qui revérifient qui appelle. Le site les appelle directement (supabase-js).
--
-- « Anonyme » : l'auteur reste enregistré (modération, suppression de compte), mais aucune fonction
-- ouverte aux utilisateurs ne renvoie son identité. Un signalement visant un contenu anonyme n'a pas de
-- cible (`target_user_id` null) : sinon le signalant la lirait dans sa propre ligne de `reports`.
--
-- Invités et comptes en quarantaine : lecture seulement.

create table public.ideas (
  id uuid primary key default gen_random_uuid(),
  author_id uuid not null references public.profiles (id) on delete cascade,
  title text not null check (char_length(title) between 4 and 80),
  body text not null default '' check (char_length(body) <= 2000),
  category text not null check (category in ('app', 'playback', 'social', 'catalog', 'design', 'other')),
  anonymous boolean not null default false,
  status text not null default 'new' check (status in ('new', 'review', 'planned', 'done', 'refused')),
  official text check (official is null or char_length(official) <= 1000),
  official_at timestamptz,
  hidden boolean not null default false,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now()
);
create index ideas_recent_idx on public.ideas (created_at desc);

create table public.idea_votes (
  idea_id uuid not null references public.ideas (id) on delete cascade,
  user_id uuid not null references public.profiles (id) on delete cascade,
  created_at timestamptz not null default now(),
  primary key (idea_id, user_id)
);

create table public.idea_comments (
  id uuid primary key default gen_random_uuid(),
  idea_id uuid not null references public.ideas (id) on delete cascade,
  author_id uuid not null references public.profiles (id) on delete cascade,
  anonymous boolean not null default false,
  body text not null check (char_length(body) between 1 and 1000),
  hidden boolean not null default false,
  created_at timestamptz not null default now()
);
create index idea_comments_idea_idx on public.idea_comments (idea_id, created_at);

-- Un avis par personne et par titre (`source:identifiant`). La note est obligatoire, le texte non.
create table public.track_reviews (
  id uuid primary key default gen_random_uuid(),
  track_key text not null check (char_length(track_key) <= 220),
  author_id uuid not null references public.profiles (id) on delete cascade,
  rating numeric(2, 1) not null check (rating between 0 and 5 and rating * 2 = trunc(rating * 2)),
  body text check (body is null or char_length(body) <= 1000),
  -- Recopiés pour la modération : le titre se reconnaît sans interroger le catalogue.
  title text not null check (char_length(title) <= 200),
  artist text not null check (char_length(artist) <= 200),
  cover_url text check (cover_url is null or char_length(cover_url) <= 500),
  hidden boolean not null default false,
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now(),
  unique (track_key, author_id)
);

alter table public.ideas enable row level security;
alter table public.idea_votes enable row level security;
alter table public.idea_comments enable row level security;
alter table public.track_reviews enable row level security;
revoke all on public.ideas, public.idea_votes, public.idea_comments, public.track_reviews from anon, authenticated;
grant all on public.ideas, public.idea_votes, public.idea_comments, public.track_reviews to service_role;

alter table public.reports drop constraint reports_target_type_check;
alter table public.reports add constraint reports_target_type_check
  check (target_type in ('profile', 'playlist', 'username', 'avatar', 'session', 'message', 'idea', 'idea_comment', 'review'));

alter table public.notifications drop constraint notifications_kind_check;
alter table public.notifications add constraint notifications_kind_check
  check (kind in ('friend_request', 'friend_accepted', 'session_invite', 'warning', 'report_update', 'moderation', 'appeal_update', 'idea_status'));

-- ── Qui peut écrire, qui voit quoi ───────────────────────────────────────

-- Un compte réel, actif : ni invité, ni en quarantaine, ni sanctionné.
create function private.require_writer() returns uuid
language plpgsql stable security definer set search_path = '' as $$
declare
  v_me uuid := auth.uid();
begin
  if v_me is null or private.effective_status(v_me) is distinct from 'active' then raise exception 'forbidden' using errcode = '42501'; end if;
  if private.me_anonymous() or private.is_anonymous(v_me) then raise exception 'guest' using errcode = '42501'; end if;
  return v_me;
end $$;

create function private.require_reader() returns uuid
language plpgsql stable security definer set search_path = '' as $$
declare
  v_me uuid := auth.uid();
begin
  if v_me is null or not private.is_active(v_me) then raise exception 'forbidden' using errcode = '42501'; end if;
  return v_me;
end $$;

create function private.require_staff() returns uuid
language plpgsql stable security definer set search_path = '' as $$
begin
  if not public.is_staff() then raise exception 'forbidden' using errcode = '42501'; end if;
  return auth.uid();
end $$;

-- Contenu montré à `p_me` : le sien toujours ; sinon ni masqué, ni écrit par un compte banni ou en
-- quarantaine. Le blocage ne s'applique qu'au contenu signé : masquer aussi l'anonyme d'une personne
-- bloquée révélerait qui l'a écrit.
create function private.content_visible(p_me uuid, p_author uuid, p_hidden boolean, p_anonymous boolean) returns boolean
language sql stable security definer set search_path = '' as $$
  select p_author = p_me
      or (not p_hidden
          and coalesce(private.effective_status(p_author), 'active') not in ('banned', 'quarantined')
          and (p_anonymous or not private.is_blocked_between(p_me, p_author)))
$$;

create function private.public_author(p_user uuid) returns jsonb
language sql stable security definer set search_path = '' as $$
  select jsonb_build_object('username', username, 'display_name', display_name, 'avatar_url', avatar_url)
  from public.profiles where id = p_user
$$;

create function private.clean_text(p_text text) returns text
language sql immutable set search_path = '' as $$
  select btrim(regexp_replace(
    regexp_replace(coalesce(p_text, ''), E'[\\x01-\\x08\\x0B-\\x1F\\x7F\\u200B-\\u200F\\u202A-\\u202E\\u2066-\\u2069]', '', 'g'),
    E'\n{3,}', E'\n\n', 'g'), E' \t\n\r')
$$;

create function private.require_clean(p_text text) returns void
language plpgsql stable security definer set search_path = '' as $$
begin
  if private.text_has_offensive(p_text) then raise exception 'offensive_text' using errcode = '22023'; end if;
end $$;

create function private.idea_json(i public.ideas, p_me uuid) returns jsonb
language sql stable security definer set search_path = '' as $$
  select jsonb_build_object(
    'id', i.id, 'title', i.title, 'body', i.body, 'category', i.category, 'anonymous', i.anonymous,
    'author', case when i.anonymous then null else private.public_author(i.author_id) end,
    'mine', i.author_id = p_me, 'status', i.status, 'official', i.official, 'official_at', i.official_at,
    'hidden', i.hidden, 'created_at', i.created_at, 'updated_at', i.updated_at,
    'votes', (select count(*) from public.idea_votes v where v.idea_id = i.id),
    'voted', exists (select 1 from public.idea_votes v where v.idea_id = i.id and v.user_id = p_me),
    'comments', (select count(*) from public.idea_comments c where c.idea_id = i.id
                 and private.content_visible(p_me, c.author_id, c.hidden, c.anonymous)))
$$;

-- ── SonaBox ──────────────────────────────────────────────────────────────

create function public.ideas_list(
  p_sort text default 'top', p_category text default null, p_status text default null,
  p_search text default null, p_mine boolean default false, p_limit int default 20, p_offset int default 0
) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  v_me uuid := private.require_reader();
  v_search text := nullif(btrim(left(coalesce(p_search, ''), 80)), '');
  v_out jsonb;
begin
  with found as (
    select i as idea, i.created_at,
           (select count(*) from public.idea_votes v where v.idea_id = i.id) as votes,
           (select count(*) from public.idea_comments c where c.idea_id = i.id
              and private.content_visible(v_me, c.author_id, c.hidden, c.anonymous)) as comments
    from public.ideas i
    where private.content_visible(v_me, i.author_id, i.hidden, i.anonymous)
      and (p_category is null or i.category = p_category)
      and (p_status is null or i.status = p_status)
      and (not coalesce(p_mine, false) or i.author_id = v_me)
      and (v_search is null or position(lower(v_search) in lower(i.title || ' ' || i.body)) > 0)
  ), page as (
    select * from found
    order by case when p_sort = 'top' then votes when p_sort = 'discussed' then comments end desc nulls last, created_at desc
    limit least(greatest(coalesce(p_limit, 20), 1), 50) offset greatest(coalesce(p_offset, 0), 0)
  )
  select jsonb_build_object(
    'total', (select count(*) from found),
    'items', coalesce((select jsonb_agg(private.idea_json(p.idea, v_me)
                       order by case when p_sort = 'top' then p.votes when p_sort = 'discussed' then p.comments end desc nulls last, p.created_at desc)
                       from page p), '[]'))
  into v_out;
  return v_out;
end $$;

create function public.idea_get(p_id uuid) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  v_me uuid := private.require_reader();
  i public.ideas;
begin
  select * into i from public.ideas where id = p_id;
  if not found or not (private.content_visible(v_me, i.author_id, i.hidden, i.anonymous) or public.is_staff()) then return null; end if;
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

create function public.idea_save(p_id uuid, p_title text, p_body text, p_category text, p_anonymous boolean) returns uuid
language plpgsql security definer set search_path = '' as $$
declare
  v_me uuid := private.require_writer();
  v_title text := regexp_replace(private.clean_text(p_title), E'\\s+', ' ', 'g');
  v_body text := private.clean_text(p_body);
  v_id uuid;
begin
  if char_length(v_title) not between 4 and 80 then raise exception 'bad_title' using errcode = '22023'; end if;
  if char_length(v_body) > 2000 then raise exception 'too_long' using errcode = '22023'; end if;
  perform private.require_clean(v_title || ' ' || v_body);
  if p_id is null then
    perform private.rate_limit('idea_h:' || v_me, 3, interval '1 hour');
    perform private.rate_limit('idea_d:' || v_me, 10, interval '1 day');
    insert into public.ideas (author_id, title, body, category, anonymous)
    values (v_me, v_title, v_body, p_category, coalesce(p_anonymous, false)) returning id into v_id;
  else
    perform private.rate_limit('idea_edit:' || v_me, 20, interval '1 hour');
    update public.ideas set title = v_title, body = v_body, category = p_category, anonymous = coalesce(p_anonymous, anonymous), updated_at = now()
     where id = p_id and author_id = v_me returning id into v_id;
    if v_id is null then raise exception 'forbidden' using errcode = '42501'; end if;
  end if;
  return v_id;
end $$;

-- Retirer ce qu'on a écrit reste possible en quarantaine.
create function public.idea_delete(p_id uuid) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_me uuid := private.require_reader();
begin
  delete from public.ideas where id = p_id and author_id = v_me;
  if not found then raise exception 'forbidden' using errcode = '42501'; end if;
end $$;

create function public.idea_vote(p_id uuid, p_on boolean) returns int
language plpgsql security definer set search_path = '' as $$
declare
  v_me uuid := private.require_writer();
begin
  perform private.rate_limit('idea_vote:' || v_me, 120, interval '1 hour');
  if not exists (select 1 from public.ideas i where i.id = p_id and private.content_visible(v_me, i.author_id, i.hidden, i.anonymous)) then
    raise exception 'not_found' using errcode = 'P0002';
  end if;
  if p_on then
    insert into public.idea_votes (idea_id, user_id) values (p_id, v_me) on conflict do nothing;
  else
    delete from public.idea_votes where idea_id = p_id and user_id = v_me;
  end if;
  return (select count(*) from public.idea_votes where idea_id = p_id);
end $$;

create function public.idea_comment(p_idea uuid, p_body text, p_anonymous boolean) returns uuid
language plpgsql security definer set search_path = '' as $$
declare
  v_me uuid := private.require_writer();
  v_body text := private.clean_text(p_body);
  v_id uuid;
begin
  if char_length(v_body) not between 1 and 1000 then raise exception 'bad_text' using errcode = '22023'; end if;
  perform private.require_clean(v_body);
  if not exists (select 1 from public.ideas i where i.id = p_idea and private.content_visible(v_me, i.author_id, i.hidden, i.anonymous)) then
    raise exception 'not_found' using errcode = 'P0002';
  end if;
  perform private.rate_limit('idea_comment:' || v_me, 10, interval '10 minutes');
  perform private.rate_limit('idea_comment_d:' || v_me, 60, interval '1 day');
  insert into public.idea_comments (idea_id, author_id, anonymous, body)
  values (p_idea, v_me, coalesce(p_anonymous, false), v_body) returning id into v_id;
  return v_id;
end $$;

create function public.idea_comment_delete(p_id uuid) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_me uuid := private.require_reader();
begin
  delete from public.idea_comments where id = p_id and author_id = v_me;
  if not found then raise exception 'forbidden' using errcode = '42501'; end if;
end $$;

-- ── Sonavis ──────────────────────────────────────────────────────────────

create function private.review_json(r public.track_reviews, p_me uuid) returns jsonb
language sql stable security definer set search_path = '' as $$
  select jsonb_build_object('id', r.id, 'rating', r.rating, 'body', r.body, 'hidden', r.hidden, 'mine', r.author_id = p_me,
    'author', private.public_author(r.author_id), 'created_at', r.created_at, 'updated_at', r.updated_at)
$$;

-- Moyenne, répartition (5 à 1 étoiles, les demies arrondies au-dessus ; 0 compte avec 1), mon avis et la liste.
create function public.reviews_for(p_track text, p_sort text default 'recent', p_limit int default 20, p_offset int default 0) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  v_me uuid := private.require_reader();
  v_out jsonb;
begin
  with seen as (
    -- Les chiffres ne comptent que les avis visibles de tous : ni masqués, ni d'un compte écarté.
    select * from public.track_reviews t
    where t.track_key = p_track and not t.hidden and coalesce(private.effective_status(t.author_id), 'active') not in ('banned', 'quarantined')
  ), page as (
    select r as review, r.rating, r.created_at, (r.body is null) as silent
    from public.track_reviews r
    where r.track_key = p_track and r.author_id <> v_me and private.content_visible(v_me, r.author_id, r.hidden, false)
    order by case when p_sort = 'best' then r.rating end desc, case when p_sort = 'worst' then r.rating end asc, (r.body is null), r.created_at desc
    limit least(greatest(coalesce(p_limit, 20), 1), 50) offset greatest(coalesce(p_offset, 0), 0)
  )
  select jsonb_build_object(
    'average', (select round(avg(rating), 1) from seen),
    'count', (select count(*) from seen),
    'histogram', (select jsonb_object_agg(n, (select count(*) from seen s where least(5, greatest(1, round(s.rating))) = n)) from generate_series(1, 5) n),
    'mine', (select private.review_json(r, v_me) from public.track_reviews r where r.track_key = p_track and r.author_id = v_me),
    'others', (select count(*) from public.track_reviews r where r.track_key = p_track and r.author_id <> v_me
               and private.content_visible(v_me, r.author_id, r.hidden, false)),
    'items', coalesce((select jsonb_agg(private.review_json(p.review, v_me)
                       order by case when p_sort = 'best' then p.rating end desc, case when p_sort = 'worst' then p.rating end asc, p.silent, p.created_at desc)
                       from page p), '[]'))
  into v_out;
  return v_out;
end $$;

create function public.review_save(p_track text, p_title text, p_artist text, p_cover text, p_rating numeric, p_body text) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_me uuid := private.require_writer();
  v_body text := nullif(private.clean_text(p_body), '');
begin
  if p_rating is null then raise exception 'rating_required' using errcode = '22023'; end if;
  if p_rating < 0 or p_rating > 5 or p_rating * 2 <> trunc(p_rating * 2) then raise exception 'bad_rating' using errcode = '22023'; end if;
  -- Les fichiers personnels et les CD ne sont qu'à une personne : pas d'avis public dessus.
  if p_track is null or char_length(p_track) > 220 or p_track !~ '^[a-z_]{2,20}:.+$' or p_track ~ '^(upload|cd):' then
    raise exception 'bad_track' using errcode = '22023';
  end if;
  if char_length(v_body) > 1000 then raise exception 'too_long' using errcode = '22023'; end if;
  perform private.require_clean(v_body);
  perform private.rate_limit('review_h:' || v_me, 40, interval '1 hour');
  perform private.rate_limit('review_d:' || v_me, 150, interval '1 day');
  insert into public.track_reviews as r (track_key, author_id, rating, body, title, artist, cover_url)
  values (p_track, v_me, p_rating, v_body,
          left(private.clean_text(p_title), 200), left(private.clean_text(p_artist), 200),
          case when p_cover ~ '^https://' and char_length(p_cover) <= 500 then p_cover end)
  on conflict (track_key, author_id) do update
    set rating = excluded.rating, body = excluded.body, title = excluded.title, artist = excluded.artist,
        cover_url = excluded.cover_url, updated_at = now();
end $$;

create function public.review_delete(p_track text) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_me uuid := private.require_reader();
begin
  delete from public.track_reviews where track_key = p_track and author_id = v_me;
end $$;

-- ── Signalement ──────────────────────────────────────────────────────────

-- Passe par `create_report` (quotas, doublons, alertes) ; l'auteur est retrouvé ici, jamais fourni par le client.
create function public.content_report(p_kind text, p_id uuid, p_reason text, p_details text) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_me uuid := private.require_writer();
  v_author uuid;
  v_anonymous boolean := false;
  v_snapshot jsonb;
begin
  if p_kind = 'idea' then
    select author_id, anonymous, jsonb_build_object('title', title, 'text', left(body, 600)) into v_author, v_anonymous, v_snapshot
      from public.ideas where id = p_id;
  elsif p_kind = 'idea_comment' then
    select author_id, anonymous, jsonb_build_object('text', left(body, 700)) into v_author, v_anonymous, v_snapshot
      from public.idea_comments where id = p_id;
  elsif p_kind = 'review' then
    select author_id, jsonb_build_object('title', left(title || ' — ' || artist, 200), 'rating', rating, 'text', left(body, 600)) into v_author, v_snapshot
      from public.track_reviews where id = p_id;
  end if;
  if v_author is null then raise exception 'not_found' using errcode = 'P0002'; end if;
  if v_author = v_me then raise exception 'cannot_report_self' using errcode = '22023'; end if;
  perform public.create_report(p_kind, case when v_anonymous then null else v_author end, p_id::text, p_reason, left(p_details, 500), v_snapshot);
end $$;

-- ── Équipe : statut des idées, modération ────────────────────────────────

create function public.staff_idea_status(p_id uuid, p_status text, p_official text) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_me uuid := private.require_staff();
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

-- Un contenu, pour la fiche d'un signalement. `author_id` sert aux sanctions ; le pseudo d'un contenu
-- anonyme n'est pas renvoyé.
create function public.staff_content(p_kind text, p_id uuid) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
begin
  perform private.require_staff();
  if p_kind = 'idea' then
    return (select jsonb_build_object('id', id, 'kind', p_kind, 'title', title, 'text', body, 'hidden', hidden, 'anonymous', anonymous,
              'author_id', author_id, 'author', case when anonymous then null else private.public_author(author_id) end, 'idea_id', id)
            from public.ideas where id = p_id);
  elsif p_kind = 'idea_comment' then
    return (select jsonb_build_object('id', id, 'kind', p_kind, 'title', null, 'text', body, 'hidden', hidden, 'anonymous', anonymous,
              'author_id', author_id, 'author', case when anonymous then null else private.public_author(author_id) end, 'idea_id', idea_id)
            from public.idea_comments where id = p_id);
  elsif p_kind = 'review' then
    return (select jsonb_build_object('id', id, 'kind', p_kind, 'title', title || ' — ' || artist, 'text', body, 'rating', rating, 'hidden', hidden,
              'anonymous', false, 'author_id', author_id, 'author', private.public_author(author_id), 'idea_id', null)
            from public.track_reviews where id = p_id);
  end if;
  return null;
end $$;

-- Pages de l'administration : idées à trier, contenus masqués, derniers avis écrits.
create function public.staff_community(p_view text) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
declare
  v_me uuid := private.require_staff();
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

create function public.staff_content_action(p_kind text, p_id uuid, p_action text, p_reason text) returns void
language plpgsql security definer set search_path = '' as $$
declare
  v_me uuid := private.require_staff();
  v_reason text := private.require_reason(p_reason);
  v_table text := case p_kind when 'idea' then 'ideas' when 'idea_comment' then 'idea_comments' when 'review' then 'track_reviews' end;
  v_count int;
begin
  if v_table is null or p_action not in ('hide', 'restore', 'delete') then raise exception 'bad_action' using errcode = '22023'; end if;
  if p_action = 'delete' then
    execute format('delete from public.%I where id = $1', v_table) using p_id;
  else
    execute format('update public.%I set hidden = $2 where id = $1', v_table) using p_id, p_action = 'hide';
  end if;
  get diagnostics v_count = row_count;
  if v_count = 0 then raise exception 'not_found' using errcode = 'P0002'; end if;
  perform private.audit(v_me, 'community.' || p_action, null, p_kind, p_id::text, v_reason);
end $$;

-- ── Export des données : les idées, commentaires, votes et avis en font partie ─

-- Ajouté chez les deux appelants, sans toucher à `private.export_data` : une autre migration la redéfinit
-- (sosie), et elle doit pouvoir passer avant ou après celle-ci.
create function private.export_community(v_me uuid) returns jsonb
language sql stable security definer set search_path = '' as $$
  select jsonb_build_object(
    'ideas', coalesce((select jsonb_agg(to_jsonb(i) - 'author_id') from public.ideas i where i.author_id = v_me), '[]'),
    'idea_comments', coalesce((select jsonb_agg(to_jsonb(c) - 'author_id') from public.idea_comments c where c.author_id = v_me), '[]'),
    'idea_votes', coalesce((select jsonb_agg(jsonb_build_object('idea', i.title, 'at', v.created_at))
                            from public.idea_votes v join public.ideas i on i.id = v.idea_id where v.user_id = v_me), '[]'),
    'reviews', coalesce((select jsonb_agg(to_jsonb(r) - 'author_id') from public.track_reviews r where r.author_id = v_me), '[]'))
$$;

create or replace function public.export_my_data() returns jsonb
language plpgsql stable security definer set search_path = '' as $$
begin
  if auth.uid() is null then raise exception 'forbidden' using errcode = '42501'; end if;
  return private.export_data(auth.uid()) || private.export_community(auth.uid());
end $$;

create or replace function public.service_export(p_user uuid) returns jsonb
language plpgsql stable security definer set search_path = '' as $$
begin
  perform private.only_service();
  return private.export_data(p_user) || private.export_community(p_user);
end $$;

-- ── Droits : les fonctions créées après « grants » se ferment à la main ──

revoke all on function
  private.require_writer(), private.require_reader(), private.require_staff(), private.content_visible(uuid, uuid, boolean, boolean),
  private.public_author(uuid), private.clean_text(text), private.require_clean(text), private.idea_json(public.ideas, uuid),
  private.review_json(public.track_reviews, uuid), private.export_community(uuid)
  from public, anon, authenticated;

revoke all on function
  public.ideas_list(text, text, text, text, boolean, int, int), public.idea_get(uuid), public.idea_save(uuid, text, text, text, boolean),
  public.idea_delete(uuid), public.idea_vote(uuid, boolean), public.idea_comment(uuid, text, boolean), public.idea_comment_delete(uuid),
  public.reviews_for(text, text, int, int), public.review_save(text, text, text, text, numeric, text), public.review_delete(text),
  public.content_report(text, uuid, text, text), public.staff_idea_status(uuid, text, text), public.staff_content(text, uuid),
  public.staff_community(text), public.staff_content_action(text, uuid, text, text)
  from public, anon, authenticated;

grant execute on function
  public.ideas_list(text, text, text, text, boolean, int, int), public.idea_get(uuid), public.idea_save(uuid, text, text, text, boolean),
  public.idea_delete(uuid), public.idea_vote(uuid, boolean), public.idea_comment(uuid, text, boolean), public.idea_comment_delete(uuid),
  public.reviews_for(text, text, int, int), public.review_save(text, text, text, text, numeric, text), public.review_delete(text),
  public.content_report(text, uuid, text, text), public.staff_idea_status(uuid, text, text), public.staff_content(text, uuid),
  public.staff_community(text), public.staff_content_action(text, uuid, text, text)
  to authenticated, service_role;
