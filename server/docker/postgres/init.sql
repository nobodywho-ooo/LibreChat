-- Kratos gets its own role and database on the same server.
CREATE ROLE kratos LOGIN PASSWORD 'kratos';
CREATE DATABASE kratos OWNER kratos;
