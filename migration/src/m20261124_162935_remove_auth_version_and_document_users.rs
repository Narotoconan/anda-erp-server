use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "ALTER TABLE users DROP COLUMN auth_version;
                 COMMENT ON TABLE users IS '系统用户账号，用于登录认证、角色授权和账号管理。删除采用软删除。';
                 COMMENT ON COLUMN users.id IS '用户 UUIDv7 主键，也是 API 使用的用户标识。';
                 COMMENT ON COLUMN users.username IS '登录用的用户名。未删除账号的用户名忽略大小写后唯一，禁用账号仍占用用户名。';
                 COMMENT ON COLUMN users.nickname IS '用户资料的显示昵称，可以重复。';
                 COMMENT ON COLUMN users.password_hash IS 'Argon2 密码哈希，用于验证登录密码和本人改密时输入的旧密码。';
                 COMMENT ON COLUMN users.role IS '用户角色。super_admin 为超管，admin 为管理员，user 为普通用户。';
                 COMMENT ON COLUMN users.status IS '账号状态。enabled 为启用，disabled 为禁用，默认启用。';
                 COMMENT ON COLUMN users.deleted_at IS '账号的软删除时间。NULL 表示未删除。';
                 COMMENT ON COLUMN users.created_at IS '账号创建时间。';
                 COMMENT ON COLUMN users.updated_at IS '账号最后一次更新的时间，包含资料、角色、状态、密码和软删除的变更。账号变更前签发的登录令牌随之失效。';",
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                "ALTER TABLE users ADD COLUMN auth_version bigint NOT NULL DEFAULT 0;
                 COMMENT ON TABLE users IS NULL;
                 COMMENT ON COLUMN users.id IS NULL;
                 COMMENT ON COLUMN users.username IS NULL;
                 COMMENT ON COLUMN users.nickname IS NULL;
                 COMMENT ON COLUMN users.password_hash IS NULL;
                 COMMENT ON COLUMN users.role IS NULL;
                 COMMENT ON COLUMN users.status IS NULL;
                 COMMENT ON COLUMN users.deleted_at IS NULL;
                 COMMENT ON COLUMN users.created_at IS NULL;
                 COMMENT ON COLUMN users.updated_at IS NULL;",
            )
            .await?;
        Ok(())
    }
}
