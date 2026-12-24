-- Sona : nouveau rôle « community » (community manager).
-- SEUL dans son fichier : Postgres refuse d'utiliser une valeur ajoutée dans la même transaction, et l'éditeur
-- SQL de Supabase exécute un fichier en une seule. À lancer AVANT 20261224000400_roles.sql, qui lui donne ses droits.
-- D'ici là, ce rôle n'a pas plus de droits qu'un compte ordinaire.
alter type public.user_role add value if not exists 'community' before 'moderator';
