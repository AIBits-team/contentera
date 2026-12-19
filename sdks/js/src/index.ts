export { createClient } from './client.js';
export type { AuthApi, CurrentUser, LoginCredentials, ContenteraClient, SchemaApi } from './client.js';

export { f } from './filter.js';
export type { FilterBuilders, OperatorValue } from './filter.js';

export type { ClientOptions, FetchLike } from './http.js';
export type { ItemsHandle } from './items.js';

export { NetworkError, ContenteraError, TimeoutError, isNetworkError, isContenteraError } from './errors.js';
export type { ErrorBody } from './errors.js';

export { MemoryTokenStorage, webTokenStorage } from './storage.js';
export type { TokenStorage, Tokens, WebStorageLike } from './storage.js';

export { variables } from './types.js';
export type {
  AnyItem,
  BulkTarget,
  Collection,
  CollectionName,
  CollectionTypes,
  CollectionsMap,
  CreateOf,
  DynamicVariable,
  FieldFilter,
  FieldName,
  Filter,
  GetQuery,
  ItemOf,
  ListQuery,
  Operators,
  Page,
  RequestOptions,
  Selected,
  SortKey,
  SystemFieldName,
  SystemFields,
  UntypedCollections,
  UpdateOf
} from './types.js';

export type { CollectionMode, FieldType, SchemaCollection, SchemaField, SchemaSnapshot } from './schema.js';

export { generateTypes, parseSchema } from './codegen/index.js';
export type { GenerateOptions } from './codegen/index.js';

export { VERSION } from './version.js';
