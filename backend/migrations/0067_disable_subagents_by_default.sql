-- 仅修改新建分组的默认权限，保留已有分组的选择。
alter table account_groups alter column allow_subagents set default false;
